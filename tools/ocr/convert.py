"""Converts the PP-OCRv5 server models (ONNX, Apache-2.0) to Core ML for the macOS app.

    python3 tools/ocr/convert.py

Reads models/{det,rec}.onnx and rec.yml. Writes {det,rec}.mlmodelc next to them, and the
recogniser's alphabet to src/ocr/alphabet.txt."""
import os, shutil
from onnxlite import load, np
import coremltools as ct
from coremltools.converters.mil import Builder as mb

SCALE = 8 # more overflows less but loses small numbers on the Neural Engine

def in_parts(k):
    """The Neural Engine has no convolution of 9x9, and one such step on the processor means a copy
    there and back. The sum of four small ones that look at shifted places is the same."""
    x, W, y = k['x'], k['weight'], None
    for a, b in ((0, 5), (5, 9)):
        for c, d in ((0, 5), (5, 9)):
            t, l = 4 - a, 4 - c # rows above and columns left of the pixel that this part still sees
            q = mb.crop(x=x, crop_height=[max(-t, 0), 0], crop_width=[max(-l, 0), 0]) if min(t, l) < 0 else x
            p = mb.conv(x=q, weight=W[:, :, a:b, c:d], pad_type='custom', pad=[max(t, 0), max(b - 5, 0), max(l, 0), max(d - 5, 0)], strides=k['strides'], dilations=k['dilations'], groups=k['groups'], **({'bias': k['bias']} if y is None and 'bias' in k else {}))
            y = p if y is None else mb.add(x=y, y=p)
    return y

def build(path, shapes, det):
    g = load(path)
    C = dict(g.init)
    alias = {}
    for n in g.nodes:
        if n.op == 'Identity': alias[n.o[0]] = n.i[0]
    def r(x):
        while x in alias: x = alias[x]
        return x
    prod = {n.o[0]: n for n in g.nodes}
    # Normalisation becomes part of the convolution before it. Left apart, a few of its numbers
    # are too large for half precision.
    fused = {}
    for n in g.nodes:
        if n.op == 'BatchNormalization' and prod[r(n.i[0])].op in ('Conv', 'ConvTranspose'):
            c = prod[r(n.i[0])]; t = c.op == 'ConvTranspose'
            scale, shift, mean, var = (C[r(q)].astype(np.float64) for q in n.i[1:5])
            f = scale / np.sqrt(var + n.a['epsilon'])
            W = C[r(c.i[1])] * f.reshape((1, -1, 1, 1) if t else (-1, 1, 1, 1))
            b = C[r(c.i[2])].reshape(-1) if len(c.i) > 2 else 0
            assert not t or c.a['group'] == 1
            fused[c.o[0]] = W.astype(np.float32), ((b - mean) * f + shift).astype(np.float32)
            alias[n.o[0]] = c.o[0]
    default = shapes[0]
    x_shape = ct.EnumeratedShapes(shapes, default=default) if len(shapes) > 1 else default
    spec = [mb.TensorSpec(shape=tuple(ct.converters.mil.mil.get_new_symbol() if len({s[i] for s in shapes}) > 1 else default[i] for i in range(4)))]
    @mb.program(input_specs=spec, opset_version=ct.target.macOS13)
    def prog(x):
        # The detector is made of parts that scale with their input (convolution, ReLU, sums), so
        # running it at 1/8 size and enlarging before the sigmoid gives the same result and
        # keeps every number within half precision.
        V = {g.inp[0]: mb.mul(x=x, y=np.float32(1 / SCALE)) if det else x}
        def v(name):
            name = r(name)
            if name in V: return V[name]
            a = C[name]
            if a.dtype.kind != 'f': return a
            return a.astype(np.float32)
        def const(name):
            name = r(name); return C.get(name)
        for n in g.nodes:
            o = n.o[0]; a = n.a; i = n.i
            if n.op in ('Identity', 'Shape') or o in alias: continue
            if n.op in ('Conv', 'ConvTranspose'):
                W, b = fused[o] if o in fused else (v(i[1]), v(i[2]) if len(i) > 2 else None)
                k = dict(x=v(i[0]), weight=W, strides=a['strides'], dilations=a['dilations'], groups=a['group'])
                if b is not None: k['bias'] = b / SCALE if det else b
                if a.get('auto_pad', 'NOTSET') == 'SAME_UPPER': k['pad_type'] = 'same'
                else:
                    p = a['pads']; k['pad_type'] = 'custom'; k['pad'] = [p[0], p[2], p[1], p[3]]
                if n.op == 'Conv' and W.shape[2:] == (9, 9): V[o] = in_parts(k)
                else: V[o] = mb.conv(**k) if n.op == 'Conv' else mb.conv_transpose(**k)
            elif n.op == 'BatchNormalization':
                scale, shift, mean, var = (v(q).astype(np.float64) for q in i[1:5])
                f = scale / np.sqrt(var + a['epsilon']); k = 1 / SCALE if det else 1
                f, c = ((q.reshape(1, -1, 1, 1)).astype(np.float32) for q in (f, (shift - mean * f) * k))
                V[o] = mb.add(x=mb.mul(x=v(i[0]), y=f), y=c)
            elif n.op == 'Relu': V[o] = mb.relu(x=v(i[0]))
            elif n.op == 'Sigmoid': V[o] = mb.sigmoid(x=mb.mul(x=v(i[0]), y=np.float32(SCALE)) if det else v(i[0]))
            elif n.op == 'MaxPool': V[o] = mb.max_pool(x=v(i[0]), kernel_sizes=a['kernel_shape'], strides=a['strides'], pad_type='same')
            elif n.op == 'AveragePool': V[o] = mb.avg_pool(x=v(i[0]), kernel_sizes=a['kernel_shape'], strides=a['strides'], pad_type='valid')
            elif n.op == 'Resize':
                s = [c for c in (const(q) for q in i[1:]) if c is not None and c.size == 4][0]
                V[o] = mb.upsample_nearest_neighbor(x=v(i[0]), scale_factor_height=int(s[2]), scale_factor_width=int(s[3]))
            elif n.op == 'Concat':
                if a['axis'] == 0: continue  # shape arithmetic
                small = lambda q: mb.mul(x=v(q), y=np.float32(1 / SCALE)) if det and prod[r(q)].op == 'Sigmoid' else v(q)
                V[o] = mb.concat(values=[small(q) for q in i], axis=a['axis'])
            elif n.op == 'Unsqueeze':
                if r(i[0]) in V: V[o] = V[r(i[0])]  # undone by the Squeeze after it
            elif n.op == 'Squeeze':
                if r(i[0]) not in V: continue
                q = V[r(i[0])]; ax = a['axes']
                V[o] = q if ax == [0] else mb.squeeze(x=q, axes=ax)
            elif n.op == 'Slice':
                if r(i[0]) not in V: continue
                k = int(const(i[1])[0]); q = V[r(i[0])]
                V[o] = mb.slice_by_index(x=q, begin=[k] + [0] * 4, end=[k + 1] + [0] * 4, begin_mask=[False] + [True] * 4, end_mask=[False] + [True] * 4, squeeze_mask=[True] + [False] * 4)
            elif n.op == 'Reshape':
                if r(i[0]) not in V: continue
                q = V[r(i[0])]; t = const(i[1]); B = default[0]
                if t is None: t = [B, 120, -1] if 'flatten' in o else [B, 1, -1, 120]
                else: t = [B if d == 0 else int(d) for d in t]
                V[o] = mb.reshape(x=q, shape=t)
            elif n.op == 'Transpose': V[o] = mb.transpose(x=v(i[0]), perm=a['perm'])
            elif n.op == 'ReduceMean' and r(i[0]) not in V: continue
            elif n.op == 'ReduceMean': V[o] = mb.reduce_mean(x=v(i[0]), axes=a['axes'], keep_dims=True)
            elif n.op == 'Div' : # x-mean / sqrt(var+eps) = layer norm
                sub = prod[r(i[0])]; root = prod[r(i[1])]; eps = float(const(prod[r(root.i[0])].i[1]))
                V[o] = mb.layer_norm(x=v(sub.i[0]), axes=[-1], epsilon=eps)
            elif n.op in ('Pow', 'Sqrt', 'Sub'): continue
            elif n.op == 'Add':
                if r(i[0]) not in V and r(i[1]) not in V: continue
                if any(q is not None and not q.any() and q.size == 1 for q in map(const, i)):
                    V[o] = v(i[0]); continue
                if any(q is not None and q.size == 1 and 0 < q.ravel()[0] < 1e-4 for q in map(const, i)): V[o] = v(i[0]); continue
                bias = det and const(i[1]) is not None
                V[o] = mb.add(x=v(i[0]), y=v(i[1]) / SCALE if bias else v(i[1]))
            elif n.op == 'Mul': V[o] = mb.mul(x=v(i[0]), y=v(i[1]))
            elif n.op == 'MatMul': V[o] = mb.matmul(x=v(i[0]), y=v(i[1]))
            elif n.op == 'Softmax': V[o] = mb.softmax(x=v(i[0]), axis=a['axis'])
            else: raise Exception(n.op)
        y = V[r(g.out[0])]
        if det: return mb.identity(x=y, name='map')
        ids = mb.reduce_argmax(x=y, axis=-1, keep_dims=False, name='ids')
        return ids, mb.reduce_max(x=y, axes=[-1], keep_dims=False, name='prob')
    out = [ct.TensorType(name='map', dtype=np.float32)] if det else [ct.TensorType(name='ids', dtype=np.int32), ct.TensorType(name='prob', dtype=np.float32)]
    return ct.convert(prog, convert_to='mlprogram', minimum_deployment_target=ct.target.macOS13,
                      compute_precision=ct.precision.FLOAT16,
                      inputs=[ct.TensorType(name='x', shape=x_shape, dtype=np.float32)], outputs=out)

def alphabet(path):
    o, on = [], False
    for l in open(path, encoding='utf8'):
        l = l.rstrip('\n')
        if l.strip() == 'character_dict:': on = True
        elif on:
            if not l.lstrip().startswith('- '): break
            v = l.lstrip()[2:]
            if len(v) >= 2 and v[0] == v[-1] and v[0] in '\'"': v = v[1:-1].replace("''", "'")
            o.append(v)
    return o + [' ']

if __name__ == '__main__':
    root = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), '../..'))
    if not os.path.exists(f'{root}/Cargo.toml'): root += '/rust'
    dir = f'{root}/models'
    jobs = [('det', [(1, 3, 1600, 1216), (1, 3, 1216, 1600)]), ('rec', [(4, 3, 48, w) for w in (320, 640, 960, 1280, 1920, 2880)])]
    for name, shapes in jobs:
        m = build(f'{dir}/{name}.onnx', shapes, name == 'det')
        shutil.rmtree(f'{dir}/{name}.mlmodelc', ignore_errors=True)
        shutil.copytree(m.get_compiled_model_path(), f'{dir}/{name}.mlmodelc') # by the system itself, without Xcode
    a = alphabet(f'{dir}/rec.yml')
    assert not any('\n' in c or '\r' in c for c in a)
    open(f'{root}/src/ocr/alphabet.txt', 'w', encoding='utf8').write('\n'.join(a) + '\n')
