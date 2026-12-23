/* The same steps as number_map.flowt. C has no maps, so this has a small one of
 * its own, which only fits this program: a table of keys and counts, that grows
 * when half of it is full. */

#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    int64_t key;
    int64_t times; /* 0 in an empty place */
} Entry;

typedef struct {
    Entry *entries;
    uint64_t room; /* a power of two */
    uint64_t count;
} Map;

static Entry *place_of(const Map *map, int64_t key) {
    uint64_t hash = (uint64_t)key * 0x9E3779B97F4A7C15;
    uint64_t at = (hash ^ hash >> 32) & (map->room - 1);
    while (map->entries[at].times != 0 && map->entries[at].key != key) {
        at = (at + 1) & (map->room - 1);
    }
    return &map->entries[at];
}

static Map with_room(uint64_t room) {
    Map map = {calloc(room, sizeof(Entry)), room, 0};
    if (map.entries == NULL) {
        exit(1);
    }
    return map;
}

static void add_one(Map *map, int64_t key) {
    if (map->count * 2 >= map->room) {
        Map larger = with_room(map->room * 2);
        for (uint64_t at = 0; at < map->room; at++) {
            if (map->entries[at].times != 0) {
                *place_of(&larger, map->entries[at].key) = map->entries[at];
            }
        }
        larger.count = map->count;
        free(map->entries);
        *map = larger;
    }
    Entry *entry = place_of(map, key);
    map->count += entry->times == 0;
    entry->key = key;
    entry->times++;
}

int main(void) {
    Map counts = with_room(16);
    int64_t seed = 42;
    for (int64_t i = 1; i <= 5000000; i++) {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        add_one(&counts, seed / 1024 % 1000000);
    }
    int64_t most = 0;
    for (uint64_t at = 0; at < counts.room; at++) {
        if (counts.entries[at].times > most) {
            most = counts.entries[at].times;
        }
    }
    int64_t found = 0;
    for (int64_t number = 1; number <= 2000000; number++) {
        found += place_of(&counts, number)->times != 0;
    }
    printf("%" PRIu64 " %" PRId64 " %" PRId64 "\n", counts.count, most, found);
    free(counts.entries);
}
