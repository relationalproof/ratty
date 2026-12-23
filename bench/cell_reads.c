// Measure rendering the newest log row while retaining 1,000 rows of history.
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <ratty.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { columns = 128, rows = 32, samples = 8192 };

static size_t private_kib(void) {
    FILE *file = fopen("/proc/self/smaps_rollup", "r");
    assert(file);
    size_t sum = 0, n;
    char line[256];
    while (fgets(line, sizeof line, file)) {
        if (sscanf(line, "Private_Clean: %zu", &n) == 1 ||
            sscanf(line, "Private_Dirty: %zu", &n) == 1)
            sum += n;
    }
    fclose(file);
    assert(sum);
    return sum;
}

static uint64_t nanos(void) {
    struct timespec now;
    assert(!clock_gettime(CLOCK_MONOTONIC, &now));
    return (uint64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

static int compare(const void *left, const void *right) {
    uint64_t a = *(const uint64_t *)left, b = *(const uint64_t *)right;
    return (a > b) - (a < b);
}

int main(void) {
    Ratty *term;
    assert(!ratty_v1_new(columns, rows, 1000, &term));
    uint64_t elapsed[samples], sum = 0;
    const char *record = "\r\n\033[32m200\033[m  GET /api/list  42 ms  界";
    size_t len = strlen(record), used;
    size_t start = private_kib();
    for (size_t i = 0; i < rows + 1000 + samples; ++i) {
        uint64_t before = nanos();
        assert(!ratty_v1_feed(term, (const uint8_t *)record, len, &used) && used == len);
        for (unsigned x = 0; x < columns; ++x) {
            RattyCell cell;
            assert(!ratty_v1_cell(term, x, rows - 1, &cell));
            sum += cell.kind + cell.fg + cell.text.len;
            for (size_t j = 0; j < cell.text.len; ++j)
                sum += cell.text.data[j];
        }
        if (i >= rows + 1000)
            elapsed[i - rows - 1000] = nanos() - before;
    }
    size_t end = private_kib();
    qsort(elapsed, samples, sizeof *elapsed, compare);
    printf("{\"samples\":%d,\"checksum\":%llu,\"p50_ns\":%llu,\"p95_ns\":%llu,"
           "\"growth_kib\":%lld}\n", samples, (unsigned long long)sum,
           (unsigned long long)elapsed[samples / 2],
           (unsigned long long)elapsed[samples * 95 / 100], (long long)end - (long long)start);
    ratty_v1_free(term);
}
