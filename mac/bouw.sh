#!/bin/bash
# Bouwt Mediacentrum.app. Met BUNDEL=1 gaan de FFmpeg-bibliotheken uit $FFMPEG_DIR mee in de app
# (zo wordt de uitgave gemaakt); zonder werkt de app alleen op een Mac met FFmpeg uit Homebrew.
set -e
cd "$(dirname "$0")/.."
cargo build --release
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
A=Mediacentrum.app/Contents
mkdir -p $A/MacOS $A/Resources
# Eerst weg, dan nieuw: zo blijft een app die nog openstaat gewoon draaien.
rm -f $A/MacOS/mediacentrum
cp target/release/mediacentrum $A/MacOS/
cp mac/Mediacentrum.icns LICENTIES.txt $A/Resources/
if [ -n "$BUNDEL" ]; then
  mkdir -p $A/Frameworks
  for l in $(otool -L $A/MacOS/mediacentrum | awk '/@rpath\/lib(av|sw)/ {print $1}'); do
    cp -L "$FFMPEG_DIR/lib/${l#@rpath/}" $A/Frameworks/
  done
  install_name_tool -add_rpath @executable_path/../Frameworks $A/MacOS/mediacentrum
  codesign --force --sign - $A/Frameworks/*.dylib
fi
cat > $A/Info.plist <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Mediacentrum</string>
<key>CFBundleIdentifier</key><string>nl.timvanbergen.mediacentrum</string>
<key>CFBundleExecutable</key><string>mediacentrum</string>
<key>CFBundleIconFile</key><string>Mediacentrum</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$V</string>
<key>CFBundleVersion</key><string>$V</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
<key>NSMusicFolderUsageDescription</key><string>Om je muziek te tonen.</string>
<key>NSPicturesFolderUsageDescription</key><string>Om je foto's te tonen.</string>
<key>NSMoviesFolderUsageDescription</key><string>Om je video's te tonen en opnamen te bewaren.</string>
<key>NSAppTransportSecurity</key><dict><key>NSAllowsArbitraryLoads</key><true/></dict>
</dict></plist>
P
codesign --force --sign - Mediacentrum.app
