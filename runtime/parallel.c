/* Parallel loops: the rounds of a loop on several threads.
 *
 * Neighbouring rounds are done together, in a chunk. Each chunk has lists of
 * its own for what its rounds add to lists outside of the loop, and keeps what
 * they print. Both are put together in the order of the rounds, so that the
 * result is the same as that of a plain loop. */

#include <errno.h>
#include <pthread.h>
#include <time.h>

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
    /* Seconds that an error waits for the rounds before its own. */
    LONGEST_WAIT = 5,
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
    /* The first chunk with a round that stops, or the number of chunks. */
    int64_t stopped_at;
    pthread_mutex_t lock;
    pthread_cond_t has_changed;
#ifdef FLOWT_GUARDED
    /* A round of a loop in an answer for a web site can stop that answer. The
     * other threads then finish what they are doing, and `pieces` gets what
     * each of them took from the memory. */
    bool is_guarded;
    bool stopped;
    const char *busy_with;
    int64_t ended;
    Pieces pieces[MOST_THREADS];
#endif
} Loop;

/* What this thread is doing, or NULL between two chunks. */
static _Thread_local Loop *busy_loop;
static _Thread_local int64_t busy_chunk;

/* Whether the next loop gets threads of its own, also inside of a round. A web site has to
 * answer several visitors wherever it is started. */
static _Thread_local bool has_own_threads;

#ifdef FLOWT_GUARDED
static bool leaves_a_loop(void) {
    return busy_loop != NULL && busy_loop->is_guarded;
}
#endif

static bool is_first_to_stop(void) {
    Loop *loop = busy_loop;
    /* The rounds of a web site have no end to wait for. */
    if (loop == NULL || shows_lines) {
        return true;
    }
    busy_loop = NULL;
    pthread_mutex_lock(&loop->lock);
    if (busy_chunk < loop->stopped_at) {
        __atomic_store_n(&loop->stopped_at, busy_chunk, __ATOMIC_RELAXED);
        pthread_cond_broadcast(&loop->has_changed);
    }
    /* Threads take the chunks in order, so all the ones before this are being done. If one
     * of them has no end, the error still has to be shown. */
    struct timespec limit;
    clock_gettime(CLOCK_REALTIME, &limit);
    limit.tv_sec += LONGEST_WAIT;
    int waited = 0;
    while (loop->shown < busy_chunk && loop->stopped_at == busy_chunk && waited != ETIMEDOUT) {
        waited = pthread_cond_timedwait(&loop->has_changed, &loop->lock, &limit);
    }
    bool is_first = loop->stopped_at == busy_chunk;
    pthread_mutex_unlock(&loop->lock);
    return is_first;
}

/* Every round has random numbers of its own, which don't depend on the thread
 * that it is on. */
static void do_round(const Loop *loop, List *parts, int64_t round) {
    start_random(loop->random + (uint64_t)round * 0xD1342543DE82EF95);
    loop->round(loop->context, parts, round);
}

static void do_chunks(Loop *loop) {
    for (;;) {
        int64_t chunk = __atomic_fetch_add(&loop->next, 1, __ATOMIC_RELAXED);
        /* This is the number of chunks if no round has stopped. */
        if (chunk >= __atomic_load_n(&loop->stopped_at, __ATOMIC_RELAXED)) {
            return;
        }
        output = &loop->outputs[chunk];
        int64_t end = (chunk + 1) * loop->length;
        end = end < loop->count ? end : loop->count;
        busy_chunk = chunk;
        busy_loop = loop;
        for (int64_t round = chunk * loop->length; round < end; round++) {
            do_round(loop, loop->parts + chunk * loop->lists, round);
        }
        output = NULL;
        busy_loop = NULL;
        pthread_mutex_lock(&loop->lock);
        loop->done[chunk] = true;
        while (loop->shown < loop->chunks && loop->done[loop->shown]) {
            Output *shown = &loop->outputs[loop->shown++];
            write_out(shown->letters, shown->length);
            free(shown->letters);
        }
        pthread_cond_broadcast(&loop->has_changed);
        pthread_mutex_unlock(&loop->lock);
    }
}

/* Does its part of a loop, until there is nothing left or a round stops. */
static void work_on(Loop *loop) {
#ifdef FLOWT_GUARDED
    if (loop->is_guarded) {
        WayOut *outer = way_out;
        WayOut mine;
        way_out = &mine;
        if (REMEMBER(mine) == 0) {
            do_chunks(loop);
        } else {
            output = NULL;
            __atomic_store_n(&loop->stopped, true, __ATOMIC_RELAXED);
        }
        way_out = outer;
        return;
    }
#endif
    do_chunks(loop);
}

static void *start_thread(void *given) {
    Loop *loop = given;
    in_loop = true;
    flowt_stack_limit = (char *)__builtin_frame_address(0) - THREAD_STACK + STACK_RESERVE;
#ifdef FLOWT_GUARDED
    busy_with = loop->busy_with;
#endif
    work_on(loop);
#ifdef FLOWT_GUARDED
    loop->pieces[__atomic_fetch_add(&loop->ended, 1, __ATOMIC_RELAXED)] = taken;
#endif
    return NULL;
}

/* After the other threads of a loop: takes over what they took, and stops the
 * answer that the loop is part of if one of them stopped. */
static void finish_guarded(Loop *loop) {
#ifdef FLOWT_GUARDED
    for (int64_t at = 0; at < loop->ended; at++) {
        Pieces *pieces = &loop->pieces[at];
        for (size_t place = 0; place < pieces->room; place++) {
            uintptr_t piece = pieces->pieces[place];
            if (piece != 0 && !write_down(&taken, piece)) {
                /* It never goes back, which is better than stopping here. */
                break;
            }
        }
        clear(pieces, true);
    }
    if (loop->stopped) {
        for (int64_t at = loop->shown; at < loop->chunks; at++) {
            free(loop->outputs[at].letters);
        }
        free(loop->outputs);
        free(loop->done);
        GO_BACK(*way_out);
    }
#else
    (void)loop;
#endif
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
    settle(list, added->size);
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
        if (part->room != 0) {
            release(list_start(part));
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

/* The lists of the chunks. */
static List *empty_lists(int64_t count) {
    int64_t size = (count + 1) * (int64_t)sizeof(List);
    return memset(resize(NULL, size), 0, (size_t)size);
}

void flowt_parallel(int64_t count, Round *round, const void *context, int64_t lists,
                    const Added *added) {
    if (count <= 0) {
        return;
    }
    Loop loop = {.round = round, .context = context, .count = count, .lists = lists};
#ifdef FLOWT_GUARDED
    loop.is_guarded = way_out != NULL;
    loop.busy_with = busy_with;
#endif
    loop.random = flowt_random_bits();
    uint64_t outer_random[4];
    memcpy(outer_random, random_state, sizeof outer_random);

    /* A loop inside a round stays on the thread of that round. */
    bool was_in_loop = in_loop;
    Output *outer_output = output;
    Loop *outer_loop = busy_loop;
    int64_t outer_chunk = busy_chunk;
    int64_t threads = in_loop && !has_own_threads ? 1 : thread_count();
    has_own_threads = false;
    if (threads > count) {
        threads = count;
    }
    if (threads == 1) {
        loop.parts = empty_lists(lists);
        for (int64_t at = 0; at < count; at++) {
            do_round(&loop, loop.parts, at);
        }
        loop.chunks = 1;
    } else {
        loop.length = (count - 1) / (threads * CHUNKS_FOR_EACH) + 1;
        loop.chunks = (count - 1) / loop.length + 1;
        loop.parts = empty_lists(loop.chunks * lists);
        loop.outputs = cleared(loop.chunks, sizeof(Output));
        loop.done = cleared(loop.chunks, sizeof(bool));
        loop.stopped_at = loop.chunks;
        pthread_mutex_init(&loop.lock, NULL);
        pthread_cond_init(&loop.has_changed, NULL);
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
        work_on(&loop);
        in_loop = was_in_loop;
        output = outer_output;
        busy_loop = outer_loop;
        busy_chunk = outer_chunk;
        for (int64_t at = 0; at < started_threads; at++) {
            pthread_join(others[at], NULL);
        }
        pthread_cond_destroy(&loop.has_changed);
        pthread_mutex_destroy(&loop.lock);
        finish_guarded(&loop);
        free(loop.outputs);
        free(loop.done);
    }
    for (int64_t at = 0; at < lists; at++) {
        join_parts(&added[at], loop.parts + at, loop.chunks, lists);
    }
    release(loop.parts);
    memcpy(random_state, outer_random, sizeof outer_random);
}
