/* Parallel loops: the rounds of a loop on several threads.
 *
 * Neighbouring rounds are done together, in a chunk. Each chunk has lists of
 * its own for what its rounds add to lists outside of the loop, and keeps what
 * they print. Both are put together in the order of the rounds, so that the
 * result is the same as that of a plain loop. */

#include <pthread.h>

/* One round. It gets the new lists of its chunk. */
typedef void Round(const void *context, List *parts, int64_t round);

/* A list outside of the loop that rounds add to, and the size of its items. */
typedef struct {
    List *list;
    int64_t size;
} Added;

enum {
    /* Rounds that wait for something slow don't need a core of their own. */
    FEWEST_THREADS = 16,
    MOST_THREADS = 256,
    CHUNKS_FOR_EACH = 8,
    THREAD_STACK = 8 << 20,
};

typedef struct {
    Round *round;
    const void *context;
    int64_t count;
    int64_t lists;
    /* How many rounds a chunk has, and how many chunks there are. */
    int64_t length;
    int64_t chunks;
    uint64_t random;
    /* For each chunk: its lists, what it prints, and whether it is done. */
    List *parts;
    Output *outputs;
    bool *done;
    /* The next chunk to do, and the next one whose output is shown. */
    int64_t next;
    int64_t shown;
    pthread_mutex_t lock;
} Loop;

/* Every round has random numbers of its own, which don't depend on the thread
 * that it is on. */
static void do_round(const Loop *loop, List *parts, int64_t round) {
    start_random(loop->random + (uint64_t)round * 0xD1342543DE82EF95);
    loop->round(loop->context, parts, round);
}

static void do_chunks(Loop *loop) {
    for (;;) {
        int64_t chunk = __atomic_fetch_add(&loop->next, 1, __ATOMIC_RELAXED);
        if (chunk >= loop->chunks) {
            return;
        }
        output = &loop->outputs[chunk];
        int64_t end = (chunk + 1) * loop->length;
        end = end < loop->count ? end : loop->count;
        for (int64_t round = chunk * loop->length; round < end; round++) {
            do_round(loop, loop->parts + chunk * loop->lists, round);
        }
        output = NULL;
        pthread_mutex_lock(&loop->lock);
        loop->done[chunk] = true;
        while (loop->shown < loop->chunks && loop->done[loop->shown]) {
            Output *shown = &loop->outputs[loop->shown++];
            write_out(shown->letters, shown->length);
            free(shown->letters);
        }
        pthread_mutex_unlock(&loop->lock);
    }
}

static void *start_thread(void *loop) {
    in_loop = true;
    flowt_stack_limit = (char *)__builtin_frame_address(0) - THREAD_STACK + STACK_RESERVE;
    do_chunks(loop);
    return NULL;
}

/* How many threads work on a loop. FLOWT_THREADS can say so. */
static int64_t thread_count(void) {
    const char *wanted = getenv("FLOWT_THREADS");
    int64_t threads = wanted == NULL ? 0 : atoi(wanted);
    if (threads < 1) {
        threads = (int64_t)sysconf(_SC_NPROCESSORS_ONLN);
        threads = threads < FEWEST_THREADS ? FEWEST_THREADS : threads;
    }
    return threads < MOST_THREADS ? threads : MOST_THREADS;
}

/* Moves the items of the parts to the end of the list, in order. */
static void join_parts(const Added *added, const List *parts, int64_t count, int64_t step) {
    List *list = added->list;
    int64_t total = list->count;
    for (int64_t at = 0; at < count; at++) {
        total += parts[at * step].count;
    }
    if (total > list->room) {
        list->items = list_memory(list->items, total, added->size);
        list->room = total;
    }
    for (int64_t at = 0; at < count; at++) {
        const List *part = &parts[at * step];
        if (part->count > 0) {
            memcpy((char *)list->items + list->count * added->size, part->items,
                   (size_t)(part->count * added->size));
            list->count += part->count;
        }
        if (part->room > 0) {
            free(part->items);
        }
    }
}

static void *cleared(int64_t count, size_t size) {
    void *memory = calloc((size_t)count + 1, size);
    if (memory == NULL) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    return memory;
}

void flowt_parallel(int64_t count, Round *round, const void *context, int64_t lists,
                    const Added *added) {
    if (count <= 0) {
        return;
    }
    Loop loop = {.round = round, .context = context, .count = count, .lists = lists};
    loop.random = next_random();
    uint64_t outer_random[4];
    memcpy(outer_random, random_state, sizeof outer_random);

    /* A loop inside a round stays on the thread of that round. */
    int64_t threads = in_loop ? 1 : thread_count();
    if (threads > count) {
        threads = count;
    }
    if (threads == 1) {
        loop.parts = cleared(lists, sizeof(List));
        for (int64_t at = 0; at < count; at++) {
            do_round(&loop, loop.parts, at);
        }
        loop.chunks = 1;
    } else {
        loop.length = (count - 1) / (threads * CHUNKS_FOR_EACH) + 1;
        loop.chunks = (count - 1) / loop.length + 1;
        loop.parts = cleared(loop.chunks * lists, sizeof(List));
        loop.outputs = cleared(loop.chunks, sizeof(Output));
        loop.done = cleared(loop.chunks, sizeof(bool));
        pthread_mutex_init(&loop.lock, NULL);
        pthread_attr_t settings;
        pthread_attr_init(&settings);
        pthread_attr_setstacksize(&settings, THREAD_STACK);
        pthread_t others[MOST_THREADS];
        int64_t started_threads = 0;
        /* This thread works too. With fewer of them it only takes longer. */
        while (started_threads < threads - 1 &&
               pthread_create(&others[started_threads], &settings, start_thread, &loop) == 0) {
            started_threads++;
        }
        pthread_attr_destroy(&settings);
        in_loop = true;
        do_chunks(&loop);
        in_loop = false;
        for (int64_t at = 0; at < started_threads; at++) {
            pthread_join(others[at], NULL);
        }
        pthread_mutex_destroy(&loop.lock);
        free(loop.outputs);
        free(loop.done);
    }
    for (int64_t at = 0; at < lists; at++) {
        join_parts(&added[at], loop.parts + at, loop.chunks, lists);
    }
    free(loop.parts);
    memcpy(random_state, outer_random, sizeof outer_random);
}
