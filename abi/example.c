#include <ratty.h>
#include <stdio.h>

int main(void) {
    const uint8_t input[] = "hello\r\nworld";
    Ratty *t = NULL;
    size_t n;
    RattyBytes text;
    if (ratty_abi_version() != RATTY_ABI_VERSION ||
        ratty_v1_new(20, 2, 100, &t) != RATTY_OK)
        return 1;
    int failed = ratty_v1_feed(t, input, sizeof input - 1, &n) != RATTY_OK ||
                 n != sizeof input - 1 || ratty_v1_text(t, &text) != RATTY_OK ||
                 fwrite(text.data, 1, text.len, stdout) != text.len;
    ratty_v1_free(t);
    return failed;
}
