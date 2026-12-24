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

# Keep the ABI implementations in distinct directories so a test cannot
# accidentally load a previous build with the same SONAME.
case "${RATTY_ABI_BACKEND:-rustc}" in
    rustc) abi_dir=build/abi ;;
    hybrid)
        case "$platform" in
            linux-x86_64) hybrid_object=build/cross/ratty_layout.linux.o ;;
            macos-arm64) hybrid_object=build/cross/ratty_layout.macos.o ;;
            *) echo "No hybrid layout object for $platform" >&2; exit 1 ;;
        esac
        abi_dir=build/abi-hybrid
        platform=hybrid-$platform
        ;;
    rattle)
        [[ $platform == linux-x86_64 ]] || { echo "Hosted Rattle requires Linux x86-64" >&2; exit 1; }
        abi_dir=build/abi-rattle
        platform=rattle-$platform
        ;;
    *) echo "Expected RATTY_ABI_BACKEND=rustc, hybrid, or rattle" >&2; exit 1 ;;
esac
