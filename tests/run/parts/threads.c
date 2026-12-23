/* What tests/run/foreign_threads.flowt calls. */
#include <pthread.h>
#include <stdint.h>

typedef int64_t Act(int64_t n);
typedef struct {
    Act *act;
    int64_t n;
} Work;

static void *work(void *given) {
    Work *todo = given;
    todo->n = todo->act(todo->n);
    return NULL;
}

int64_t on_a_thread(Act *act, int64_t n) {
    Work todo = {act, n};
    pthread_t thread;
    if (pthread_create(&thread, NULL, work, &todo) != 0) {
        return -1;
    }
    pthread_join(thread, NULL);
    return todo.n;
}
