# Shared object identity and runtime search path for consumers beside the library.
case "$(uname -s)" in
    Linux)
        platform=linux-$(uname -m)
        library=libratty.so.1
        link=libratty.so
        identity="-Wl,-soname,$library"
        origin='$ORIGIN'
        ;;
    Darwin)
        platform=macos-$(uname -m)
        library=libratty.1.dylib
        link=libratty.dylib
        identity="-Wl,-install_name,@rpath/$library"
        origin=@loader_path
        ;;
    *) echo "Expected Linux or macOS" >&2; exit 1 ;;
esac
