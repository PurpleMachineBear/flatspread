#!/bin/sh
# Builds Flatspread. macOS: build/Flatspread.app, or the path given; Linux: build/flatspread
set -eu
cd "$(dirname "$0")"
D=.
R=$D/target/release
mkdir -p build
if [ "$(uname)" = Darwin ]; then
  # Only macOS needs the USB helper. The app knows its checksum, and starts no other.
  (cd $D && cargo build --release --bin flatspread-usb)
  cp "$R/flatspread-usb" build/flatspread-usb.signed
  codesign --force --sign - build/flatspread-usb.signed
  FLATSPREAD_USB_SHA256=$(shasum -a 256 build/flatspread-usb.signed | cut -c 1-64)
  export FLATSPREAD_USB_SHA256
fi
(cd $D && cargo build --release --bin flatspread)
if [ "$(uname)" != Darwin ]; then
  install -m 755 "$R/flatspread" build/flatspread
  if [ -f $D/models/rec.onnx ]; then
    mkdir -p build/models
    cp $D/models/det.onnx $D/models/rec.onnx build/models/
  else
    echo "Without text recognition; see tools/models.sh"
  fi
  echo "build/flatspread"
  exit 0
fi
# Put together aside and swapped in, so that a running copy keeps its own files.
APP=${1:-build/Flatspread.app}
N=$APP.new
rm -rf "$N"
mkdir -p "$N/Contents/MacOS"
cp "$R/flatspread" "$N/Contents/MacOS/Flatspread"
mv build/flatspread-usb.signed "$N/Contents/MacOS/flatspread-usb"
mkdir -p "$N/Contents/Resources/models"
if [ -d $D/models/rec.mlmodelc ]; then
  cp -R $D/models/det.mlmodelc $D/models/rec.mlmodelc "$N/Contents/Resources/models/"
else
  echo "Without text recognition; see tools/models.sh"
fi
cp -R LICENSES "$N/Contents/Resources/"
I=$N.iconset
rm -rf "$I"
mkdir "$I"
for n in 16 32 128 256 512; do
  sips -z $n $n icon/icon.png --out "$I/icon_${n}x$n.png" > /dev/null
  sips -z $((n * 2)) $((n * 2)) icon/icon.png --out "$I/icon_${n}x$n@2x.png" > /dev/null
done
iconutil -c icns -o "$N/Contents/Resources/icon.icns" "$I"
rm -rf "$I"
cat > "$N/Contents/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Flatspread</string>
<key>CFBundleIdentifier</key><string>local.flatspread</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundleName</key><string>Flatspread</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.2</string>
<key>CFBundleDevelopmentRegion</key><string>en</string>
<key>CFBundleLocalizations</key><array><string>en</string><string>zh-Hant</string><string>zh-Hans</string></array>
<key>LSMinimumSystemVersion</key><string>12.3</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict></plist>
P
codesign --force --sign - "$N"
[ "$(shasum -a 256 < "$N/Contents/MacOS/flatspread-usb" | cut -c 1-64)" = "$FLATSPREAD_USB_SHA256" ]
rm -rf "$APP.old"
[ ! -e "$APP" ] || mv "$APP" "$APP.old"
mv "$N" "$APP"
rm -rf "$APP.old"
echo "$APP"
