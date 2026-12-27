// Runs the two reading models through Core ML.
#import <CoreML/CoreML.h>
#include <string.h>

/// units: 1 = CPU and GPU, 3 = CPU and Neural Engine
void *ocrOpen(const char *path, int units, char *why, long room) {
    @autoreleasepool {
        MLModelConfiguration *c = [MLModelConfiguration new];
        c.computeUnits = (MLComputeUnits)units;
        NSError *e = nil;
        MLModel *m = [MLModel modelWithContentsOfURL:[NSURL fileURLWithPath:@(path)] configuration:c error:&e];
        if (m) return (void *)CFBridgingRetain(m);
        strlcpy(why, e.localizedDescription.UTF8String ?: "unknown", room);
        return NULL;
    }
}

static BOOL copyOut(MLMultiArray *a, void *out, long count) {
    if (!a || a.count != count || (a.dataType != MLMultiArrayDataTypeFloat32 && a.dataType != MLMultiArrayDataTypeInt32)) return NO;
    // The rows of an array may lie apart in memory.
    NSInteger n = a.shape.count, row = a.shape[n - 1].integerValue;
    if (a.strides[n - 1].integerValue != 1) return NO;
    const char *from = a.dataPointer;
    for (long i = 0; i < count / row; i++) {
        long at = 0, k = i;
        for (NSInteger d = n - 2; d >= 0; d--) {
            long s = a.shape[d].integerValue;
            at += k % s * a.strides[d].integerValue;
            k /= s;
        }
        memcpy((char *)out + i * row * 4, from + at * 4, row * 4);
    }
    return YES;
}

/// Feeds x (single precision, 4 dimensions) and copies out the named results, 4 bytes an item.
int ocrRun(void *model, float *x, const long *dims, int results, const char **names, void **out, const long *counts, char *why, long room) {
    @autoreleasepool {
        NSError *e = nil;
        NSMutableArray *shape = [NSMutableArray new], *strides = [NSMutableArray new];
        long s = dims[0] * dims[1] * dims[2] * dims[3];
        for (int i = 0; i < 4; i++) {
            [shape addObject:@(dims[i])];
            [strides addObject:@(s /= dims[i])];
        }
        MLMultiArray *a = [[MLMultiArray alloc] initWithDataPointer:x shape:shape dataType:MLMultiArrayDataTypeFloat32 strides:strides deallocator:nil error:&e];
        id<MLFeatureProvider> in = a ? [[MLDictionaryFeatureProvider alloc] initWithDictionary:@{@"x": a} error:&e] : nil;
        id<MLFeatureProvider> r = in ? [(__bridge MLModel *)model predictionFromFeatures:in error:&e] : nil;
        for (int i = 0; r && i < results; i++) {
            if (!copyOut([r featureValueForName:@(names[i])].multiArrayValue, out[i], counts[i])) {
                strlcpy(why, "unexpected result", room);
                return 0;
            }
        }
        if (!r) strlcpy(why, e.localizedDescription.UTF8String ?: "unknown", room);
        return r != nil;
    }
}

void ocrClose(void *model) {
    if (model) CFRelease(model);
}
