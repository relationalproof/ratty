// Enter the hosted runtime from foreign threads. Transfer handles only after
// joining the previous owner, then release them through the same library.
#include <assert.h>
#include <pthread.h>
#include <ratty.h>
#include <string.h>

static void *create(void *arg) {
    const char *text = arg;
    Ratty *term = NULL;
    assert(ratty_v1_new(12, 3, 16, &term) == RATTY_OK);
    size_t consumed = 0;
    assert(ratty_v1_feed(term, (const uint8_t *)text, strlen(text), &consumed) == RATTY_OK);
    assert(consumed == strlen(text));
    return term;
}

int main(void) {
    char lines[][16] = {"alpha", "beta", "gamma", "delta"};
    pthread_t threads[4];
    for (int round = 0; round < 8; ++round) {
        for (size_t i = 0; i < 4; ++i)
            assert(pthread_create(&threads[i], NULL, create, lines[i]) == 0);
        for (size_t i = 0; i < 4; ++i) {
            void *term = NULL;
            assert(pthread_join(threads[i], &term) == 0);
            RattyBytes bytes;
            assert(ratty_v1_text(term, &bytes) == RATTY_OK);
            assert(bytes.len >= strlen(lines[i]));
            assert(memcmp(bytes.data, lines[i], strlen(lines[i])) == 0);
            ratty_v1_free(term);
        }
    }
}
