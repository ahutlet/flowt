/* The same steps as words.flowt. C has no maps, so this has a small one of its
 * own: a table of words and counts, that grows when half of it is full. */

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    char *word; /* NULL in an empty place */
    int64_t times;
} Entry;

typedef struct {
    Entry *entries;
    uint64_t room; /* a power of two */
    uint64_t count;
} Map;

static Entry *place_of(const Map *map, const char *word) {
    uint64_t hash = 0xCBF29CE484222325;
    for (const char *letter = word; *letter != 0; letter++) {
        hash = (hash ^ (unsigned char)*letter) * 0x100000001B3;
    }
    uint64_t at = (hash ^ hash >> 32) & (map->room - 1);
    while (map->entries[at].word != NULL && strcmp(map->entries[at].word, word) != 0) {
        at = (at + 1) & (map->room - 1);
    }
    return &map->entries[at];
}

static Map new_map(uint64_t room) {
    Map map = {.entries = calloc(room, sizeof(Entry)), .room = room};
    if (map.entries == NULL) {
        exit(1);
    }
    return map;
}

static void grow(Map *map) {
    Map grown = new_map(map->room * 2);
    grown.count = map->count;
    for (uint64_t at = 0; at < map->room; at++) {
        if (map->entries[at].word != NULL) {
            *place_of(&grown, map->entries[at].word) = map->entries[at];
        }
    }
    free(map->entries);
    *map = grown;
}

int main(void) {
    Map counts = new_map(16);
    int64_t seed = 42;
    for (int64_t i = 1; i <= 3000000; i++) {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        char word[32];
        snprintf(word, sizeof word, "word%" PRId64, seed / 1024 % 50000);
        if (counts.count * 2 >= counts.room) {
            grow(&counts);
        }
        Entry *entry = place_of(&counts, word);
        if (entry->word == NULL) {
            entry->word = strdup(word);
            counts.count++;
        }
        entry->times++;
    }
    int64_t most = 0;
    for (uint64_t at = 0; at < counts.room; at++) {
        if (counts.entries[at].times > most) {
            most = counts.entries[at].times;
        }
        free(counts.entries[at].word);
    }
    printf("%" PRIu64 " %" PRId64 "\n", counts.count, most);
    free(counts.entries);
}
