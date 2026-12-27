use std::{env, path::Path, process::Command};

fn cc(args: &[&str]) -> String {
    let o = Command::new("cc").args(args).output().expect("a C compiler is needed");
    assert!(o.status.success(), "cc {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn main() {
    println!("cargo:rustc-check-cfg=cfg(turbo3)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/window.m");
    println!("cargo:rerun-if-changed=src/ocr.m");
    println!("cargo:rerun-if-changed=src/usb_layout.c");
    let out = env::var("OUT_DIR").unwrap();
    let mac = env::var("CARGO_CFG_TARGET_OS").unwrap() == "macos";
    let mut include = vec!["-I/usr/include/libusb-1.0".to_string()];
    if mac {
        let brew = ["/opt/homebrew", "/usr/local"].into_iter().find(|p| Path::new(p).join("lib/libturbojpeg.a").exists()).expect("brew install jpeg-turbo libusb");
        // The linker prefers a shared library, so show it a folder that has only the static ones:
        // the finished app must run without Homebrew.
        for l in ["libturbojpeg.a", "libusb-1.0.a"] {
            let _ = std::fs::remove_file(format!("{out}/{l}")); // an earlier copy is read-only
            std::fs::copy(format!("{brew}/lib/{l}"), format!("{out}/{l}")).expect(l);
        }
        println!("cargo:rustc-link-search=native={out}");
        include = vec![format!("-I{brew}/include"), format!("-I{brew}/include/libusb-1.0")];
        cc(&["-c", "-O2", "-fobjc-arc", "-mmacosx-version-min=12.0", "src/window.m", "-o", &format!("{out}/window.o")]);
        cc(&["-c", "-O2", "-fobjc-arc", "-mmacosx-version-min=12.0", "src/ocr.m", "-o", &format!("{out}/ocr.o")]);
        for a in [&format!("{out}/window.o"), &format!("{out}/ocr.o"), "-framework", "CoreML", "-framework", "Cocoa", "-framework", "WebKit"] {
            println!("cargo:rustc-link-arg-bin=flatspread={a}");
        }
    }
    let inc: Vec<&str> = include.iter().map(|s| s.as_str()).collect();
    cc(&[&inc[..], &["-fsyntax-only", "src/usb_layout.c"]].concat());
    // libjpeg-turbo 3 can decode parts of an image.
    if cc(&[&inc[..], &["-E", "-include", "turbojpeg.h", "-x", "c", "/dev/null"]].concat()).contains("tj3SetCroppingRegion") {
        println!("cargo:rustc-cfg=turbo3");
    }
}
