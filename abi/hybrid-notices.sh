# Package the notices from the compiler checkout that emitted the bridge.
for notice in RATTLE-LICENSE RATTLE-NOTICE OSC7501-LICENSE rattle-licenses.tar.gz; do
    cp "build/cross/$notice" "$out/"
    files+=("$notice")
done
