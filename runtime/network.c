/* The network, for library/network.flowt: HTTP/1.1 on plain sockets, "https://"
 * through libcurl, and connections of the program's own.
 *
 * A server has a thread for each connection, which reads whole requests and
 * sends the answers. In between a request waits in a queue until the program
 * takes it. So a slow visitor never holds up the others, and the program never
 * shares anything with these threads but the queue. */

#include <arpa/inet.h>
#include <dlfcn.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#ifdef __GLIBC__
#include <malloc.h>
#endif
#include <signal.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>

enum {
    MOST_HEAD = 64 << 10,
    MOST_BODY = 16 << 20,
    MOST_ANSWER = 256 << 20,
    MOST_CONNECTIONS = 512,
    MOST_ADDRESSES = 8,
    SECONDS_TO_WAIT = 30,
    /* For the answers that are on their way when the program should end. Docker waits for
     * ten seconds before it ends one the hard way. */
    SECONDS_TO_END = 8,
    /* For those who are still sending their request then, and for those who only have to get
     * the rest of their answer. */
    SECONDS_TO_SEND = 4,
    SECONDS_TO_GET = 6,
    /* Bytes of a body in each second. */
    SLOWEST_BODY = 16 << 10,
    CONNECTION_STACK = 256 << 10,
    /* In microseconds. */
    MOMENT = 50 * 1000,
};

typedef struct {
    char *letters;
    size_t length;
    size_t room;
} Bytes;

/* A visitor. Its thread waits for `answered` after each request. */
typedef struct Connection {
    int socket;
    /* Their address, and the part of it that all computers in one house share. */
    char visitor[INET6_ADDRSTRLEN];
    uint64_t house;
    /* Since when this waits for a request, in microseconds, or 0 while there is one to
     * answer. Only the lock of the server can make it 0. */
    int64_t waits_since;
    /* Whether some of the next request is here. */
    bool has_started;
    /* Whether it had to make room for somebody else. */
    bool leaves;
    struct Connection *older;
    struct Connection *newer;
    Bytes input;
    /* The request: how much of the input its two parts take. */
    size_t head;
    size_t body;
    /* Whether the visitor may ask for more after this. */
    bool stays;
    /* The answer, ready to send, and how much of it comes before the empty
     * line. */
    Bytes output;
    size_t answer_head;
    /* A file that comes after that, or -1, and which part of it. */
    int file;
    int64_t file_start;
    int64_t file_length;
    bool answered;
    pthread_cond_t wake;
    struct Connection *next;
} Connection;

typedef struct {
    int sockets[MOST_ADDRESSES];
    int count;
    pthread_mutex_t lock;
    pthread_cond_t has_request;
    Connection *first;
    Connection *last;
    /* All visitors, the newest one first. Those who leave don't count any more, but have their
     * socket for a moment longer. */
    Connection *newest;
    int connections;
    int leaving;
    /* How many of them can be here at once. */
    int places;
    /* Whether the program was told to end. */
    bool ends;
    pthread_cond_t has_left;
    pthread_t welcomes;
} Server;

/* These don't stop the program when there is no memory. One visitor who asks
 * for too much shouldn't end it for everyone. */
static bool add_bytes(Bytes *bytes, const char *letters, size_t length) {
    if (length == 0) {
        return true;
    }
    if (length > bytes->room - bytes->length) {
        size_t room = bytes->room * 2 + length;
        char *larger = realloc(bytes->letters, room);
        if (larger == NULL) {
            return false;
        }
        bytes->letters = larger;
        bytes->room = room;
    }
    memcpy(bytes->letters + bytes->length, letters, length);
    bytes->length += length;
    return true;
}

static bool add_string(Bytes *bytes, const char *text) {
    return add_bytes(bytes, text, strlen(text));
}

/* Reads some more. Nothing comes at the end, after an error, or after waiting
 * for too long. */
static bool receive(int socket, Bytes *input) {
    char buffer[16 << 10];
    ssize_t length;
    do {
        length = recv(socket, buffer, sizeof buffer, 0);
    } while (length < 0 && errno == EINTR);
    return length > 0 && add_bytes(input, buffer, (size_t)length);
}

static bool send_all(int socket, const char *letters, size_t length) {
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL;
#else
    int flags = 0;
#endif
    while (length > 0) {
        ssize_t sent = send(socket, letters, length, flags);
        if (sent < 0 && errno == EINTR) {
            continue;
        }
        if (sent <= 0) {
            return false;
        }
        letters += sent;
        length -= (size_t)sent;
    }
    return true;
}

static void prepare(int socket) {
    /* Programs that this one starts have nothing to do with it. */
    fcntl(socket, F_SETFD, FD_CLOEXEC);
    struct timeval limit = {.tv_sec = SECONDS_TO_WAIT};
    setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO, &limit, sizeof limit);
    int yes = 1;
    setsockopt(socket, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof yes);
#ifdef SO_NOSIGPIPE
    setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
#endif
}

/* The rules of HTTP are in library/web_rules.flowt, which gets the bytes of a message as they
 * came. */

/* What a message says about itself, in the order of Head in that file. */
typedef struct {
    int64_t refusal;
    int64_t status;
    int64_t body;
    bool in_chunks;
    bool expects;
    bool stays;
} MessageHead;

int64_t flowt_web_head_end(const List *bytes);
void flowt_web_request(const List *head, int64_t most, MessageHead *result);
void flowt_web_answer(const List *head, int64_t most, MessageHead *result);
bool flowt_web_has_header(const Text *name, const List *headers);
void flowt_web_headers(const Text *headers, Text *lines);
int64_t flowt_web_join(List *bytes, int64_t head, int64_t most);
void flowt_web_shown(const Text *head, Text *shown);

/* The first bytes of a message as a list, which only looks at them. */
static List first_bytes(const Bytes *input, size_t length) {
    return (List){input->letters, (int64_t)length, 0};
}

/* Where the first part of a message ends. 0 if it isn't all there yet. */
static size_t find_head(const Bytes *input) {
    List all = first_bytes(input, input->length);
    return (size_t)flowt_web_head_end(&all);
}

static bool has_header(const Bytes *headers, const char *name) {
    List all = first_bytes(headers, headers->length);
    Text wanted = {name, (int64_t)strlen(name), LETTERS_IN_PROGRAM};
    return flowt_web_has_header(&wanted, &all);
}

/* Serving */

static double now_in_seconds(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
}

/* The words are for whoever looks at it in a browser. */
static void refuse_request(int socket, const char *status, const char *words) {
    char answer[512];
    int length = snprintf(answer, sizeof answer,
                          "HTTP/1.1 %s\r\nContent-Type: text/plain; charset=utf-8\r\n"
                          "Content-Length: %zu\r\nConnection: close\r\n\r\n%s",
                          status, strlen(words), words);
    send_all(socket, answer, (size_t)length);
    /* What is still coming would otherwise throw the answer away, so it is read and forgotten
     * for a while. A browser shows the answer after it has sent everything. */
    shutdown(socket, SHUT_WR);
    char rest[16 << 10];
    double end = now_in_seconds() + SECONDS_TO_WAIT;
    while (now_in_seconds() < end && recv(socket, rest, sizeof rest, 0) > 0) {
    }
}

/* Reads one whole request. Refuses what this server can't deal with, and those
 * who send so slowly that they only take up a place. */
static bool read_request(Connection *connection) {
    Bytes *input = &connection->input;
    int socket = connection->socket;
    size_t head;
    double start = input->length > 0 ? now_in_seconds() : 0;
    while ((head = find_head(input)) == 0) {
        if (start != 0 && now_in_seconds() - start > SECONDS_TO_WAIT) {
            refuse_request(socket, "408 Request Timeout", "This took too long to arrive.\n");
            return false;
        }
        if (input->length > MOST_HEAD) {
            refuse_request(socket, "431 Request Header Fields Too Large",
                           "The head of this request is too large.\n");
            return false;
        }
        if (!receive(socket, input)) {
            return false;
        }
        __atomic_store_n(&connection->has_started, true, __ATOMIC_RELAXED);
        start = start == 0 ? now_in_seconds() : start;
    }
    List first = first_bytes(input, head);
    MessageHead about = {0};
    flowt_web_request(&first, MOST_BODY, &about);
    if (about.refusal != 0) {
        if (about.refusal == 413) {
            refuse_request(socket, "413 Content Too Large",
                           "This is too large. Up to 16 MB can be sent at once.\n");
        } else if (about.refusal == 411) {
            refuse_request(socket, "411 Length Required", "This has to say how long it is.\n");
        } else {
            refuse_request(socket, "400 Bad Request", "This isn't a request that can be read.\n");
        }
        return false;
    }
    int64_t body = about.body;
    size_t end = head + (size_t)body;
    if (input->length < end && about.expects) {
        const char *go_on = "HTTP/1.1 100 Continue\r\n\r\n";
        send_all(socket, go_on, strlen(go_on));
    }
    double limit = SECONDS_TO_WAIT + (double)body / SLOWEST_BODY;
    start = now_in_seconds();
    while (input->length < end) {
        if (now_in_seconds() - start > limit) {
            refuse_request(socket, "408 Request Timeout", "This took too long to arrive.\n");
            return false;
        }
        if (!receive(socket, input)) {
            return false;
        }
    }
    /* What comes after it can be a picture. */
    if (!is_text(input->letters, (int64_t)head)) {
        refuse_request(socket, "400 Bad Request", "This isn't a request that can be read.\n");
        return false;
    }
    connection->head = head;
    connection->body = (size_t)body;
    connection->stays = about.stays;
    return true;
}

typedef struct {
    Server *server;
    Connection *connection;
} Visit;

/* Sends a part of a file, bit by bit. Fails if the file got shorter. */
static bool send_file(int socket, int file, int64_t start, int64_t length) {
    char piece[32 << 10];
    while (length > 0) {
        size_t most = length < (int64_t)sizeof piece ? (size_t)length : sizeof piece;
        ssize_t got = pread(file, piece, most, (off_t)start);
        if (got < 0 && errno == EINTR) {
            continue;
        }
        if (got <= 0 || !send_all(socket, piece, (size_t)got)) {
            return false;
        }
        start += got;
        length -= got;
    }
    return true;
}

/* From now on this waits for the visitor. Either this sees that the program should end, or
 * end_visits sees that this waits. */
static bool goes_on(Server *server, Connection *connection) {
    __atomic_store_n(&connection->has_started, connection->input.length > 0, __ATOMIC_SEQ_CST);
    __atomic_store_n(&connection->waits_since, (int64_t)(now_in_seconds() * 1e6),
                     __ATOMIC_SEQ_CST);
    return !__atomic_load_n(&server->ends, __ATOMIC_SEQ_CST);
}

static void leave(Server *server, Connection *connection) {
    /* From now on nobody else touches its socket. */
    pthread_mutex_lock(&server->lock);
    server->connections -= !connection->leaves;
    server->leaving += !connection->leaves;
    connection->leaves = true;
    pthread_mutex_unlock(&server->lock);
    close(connection->socket);
    pthread_mutex_lock(&server->lock);
    server->leaving--;
    if (connection->older != NULL) {
        connection->older->newer = connection->newer;
    }
    if (connection->newer != NULL) {
        connection->newer->older = connection->older;
    } else {
        server->newest = connection->older;
    }
    pthread_cond_broadcast(&server->has_left);
    if (server->ends) {
        pthread_cond_broadcast(&server->has_request);
    }
    /* After the last visitor, the server can go as soon as this lets go of it. */
    pthread_mutex_unlock(&server->lock);
    free(connection->input.letters);
    free(connection->output.letters);
    pthread_cond_destroy(&connection->wake);
    free(connection);
}

static void *serve_connection(void *given) {
    Visit visit = *(Visit *)given;
    free(given);
    Server *server = visit.server;
    Connection *connection = visit.connection;
    Bytes *input = &connection->input;
    Bytes *output_bytes = &connection->output;
    bool stays = true;
    while (stays && goes_on(server, connection) && read_request(connection)) {
        pthread_mutex_lock(&server->lock);
        __atomic_store_n(&connection->waits_since, 0, __ATOMIC_RELAXED);
        connection->answered = false;
        connection->next = NULL;
        if (server->last == NULL) {
            server->first = connection;
        } else {
            server->last->next = connection;
        }
        server->last = connection;
        pthread_cond_signal(&server->has_request);
        while (!connection->answered) {
            pthread_cond_wait(&connection->wake, &server->lock);
        }
        stays = connection->stays && !server->ends && !connection->leaves;
        pthread_mutex_unlock(&server->lock);
        const char *last = stays ? "\r\n" : "Connection: close\r\n\r\n";
        size_t head = connection->answer_head;
        stays = send_all(connection->socket, output_bytes->letters, head) &&
                send_all(connection->socket, last, strlen(last)) &&
                send_all(connection->socket, output_bytes->letters + head,
                         output_bytes->length - head) &&
                (connection->file < 0 || send_file(connection->socket, connection->file,
                                                   connection->file_start,
                                                   connection->file_length)) &&
                stays;
        if (connection->file >= 0) {
            close(connection->file);
            connection->file = -1;
        }
        output_bytes->length = 0;
        /* The next request may have started already. */
        size_t end = connection->head + connection->body;
        memmove(input->letters, input->letters + end, input->length - end);
        input->length -= end;
    }
    leave(server, connection);
    return NULL;
}

/* Who the visitor is. One of them can have as many addresses of the new kind as they want,
 * but the first half of those is always the same. */
static void remember_visitor(Connection *connection, const struct sockaddr_storage *from) {
    const char *shown = NULL;
    if (from->ss_family == AF_INET) {
        const struct sockaddr_in *old = (const struct sockaddr_in *)from;
        shown = inet_ntop(AF_INET, &old->sin_addr, connection->visitor, INET6_ADDRSTRLEN);
        connection->house = old->sin_addr.s_addr;
    } else if (from->ss_family == AF_INET6) {
        const struct sockaddr_in6 *new = (const struct sockaddr_in6 *)from;
        shown = inet_ntop(AF_INET6, &new->sin6_addr, connection->visitor, INET6_ADDRSTRLEN);
        memcpy(&connection->house, &new->sin6_addr, sizeof connection->house);
    }
    if (shown == NULL) {
        connection->visitor[0] = '\0';
    }
}

/* Whether something came that wasn't read yet. */
static bool has_news(const Connection *connection) {
    char sign;
    return recv(connection->socket, &sign, 1, MSG_PEEK | MSG_DONTWAIT) > 0;
}

/* Makes room when all places are taken: from the house that has the most of them, whoever
 * waits longest without a request. Whoever just came in or sent one stays. So nobody can keep
 * the others out by only sitting there. This needs the lock. */
static bool make_room(Server *server) {
    Connection *found = NULL;
    int most = 0;
    int64_t longest = 0;
    int64_t just_now = (int64_t)(now_in_seconds() * 1e6) - MOMENT;
    for (Connection *at = server->newest; at != NULL; at = at->older) {
        int64_t since = __atomic_load_n(&at->waits_since, __ATOMIC_RELAXED);
        if (at->leaves || since == 0 || since > just_now) {
            continue;
        }
        int same = 0;
        for (Connection *other = server->newest; other != NULL; other = other->older) {
            same += !other->leaves && other->house == at->house;
        }
        bool is_first = same > most || (same == most && since < longest);
        if (is_first && !has_news(at)) {
            found = at;
            most = same;
            longest = since;
        }
    }
    if (found == NULL) {
        return false;
    }
    found->leaves = true;
    server->connections--;
    server->leaving++;
    /* Nothing more comes from there. If a request was just read, it still gets its answer. */
    shutdown(found->socket, SHUT_RD);
    return true;
}

/* Gives a new visitor a thread, or sends them away if all places are busy. */
static void welcome(Server *server, int socket, const struct sockaddr_storage *from) {
    prepare(socket);
    Connection *connection = calloc(1, sizeof *connection);
    Visit *visit = connection == NULL ? NULL : malloc(sizeof *visit);
    bool has_room = false;
    if (visit != NULL) {
        connection->socket = socket;
        connection->file = -1;
        connection->waits_since = (int64_t)(now_in_seconds() * 1e6);
        remember_visitor(connection, from);
        pthread_cond_init(&connection->wake, NULL);
        *visit = (Visit){server, connection};
        pthread_mutex_lock(&server->lock);
        has_room = server->connections < server->places;
        if (has_room) {
            server->connections++;
            connection->older = server->newest;
            if (server->newest != NULL) {
                server->newest->newer = connection;
            }
            server->newest = connection;
        }
        pthread_mutex_unlock(&server->lock);
    }
    const char *busy = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    if (has_room) {
        pthread_attr_t settings;
        pthread_attr_init(&settings);
        pthread_attr_setstacksize(&settings, CONNECTION_STACK);
        pthread_attr_setdetachstate(&settings, PTHREAD_CREATE_DETACHED);
        pthread_t thread;
        int error = pthread_create(&thread, &settings, serve_connection, visit);
        pthread_attr_destroy(&settings);
        if (error == 0) {
            return;
        }
        free(visit);
        send_all(socket, busy, strlen(busy));
        leave(server, connection);
        return;
    }
    if (visit != NULL) {
        pthread_cond_destroy(&connection->wake);
    }
    free(visit);
    free(connection);
    send_all(socket, busy, strlen(busy));
    close(socket);
}

/* The system tells a program to end with a signal, such as after Ctrl+C or "docker stop".
 * All servers of the program look at this pipe, and nobody ever reads from it. */
static int end_pipe[2] = {-1, -1};
static volatile sig_atomic_t end_signal;

static void hear_the_end(int signal) {
    int before = errno;
    end_signal = signal;
    ssize_t ignored = write(end_pipe[1], "", 1);
    (void)ignored;
    errno = before;
}

/* How many visitors there is room for. Many systems let a program have only 256 or 1024 files
 * open, and it can ask for more. If that isn't enough, some stay free for its own files: a Mac
 * throws a visitor out when there is none left, and doesn't let them wait. */
static int count_places(void) {
    struct rlimit limit;
    rlim_t wanted = 2 * MOST_CONNECTIONS + 1024;
    if (getrlimit(RLIMIT_NOFILE, &limit) != 0) {
        return MOST_CONNECTIONS;
    }
    if (limit.rlim_cur < wanted) {
        rlim_t before = limit.rlim_cur;
        limit.rlim_cur = limit.rlim_max < wanted ? limit.rlim_max : wanted;
        if (setrlimit(RLIMIT_NOFILE, &limit) != 0) {
            limit.rlim_cur = before;
        }
    }
    if (limit.rlim_cur >= wanted) {
        return MOST_CONNECTIONS;
    }
    int places = (int)limit.rlim_cur / 2;
    return places < 1 ? 1 : places < MOST_CONNECTIONS ? places : MOST_CONNECTIONS;
}

/* Finds a place for the next visitor before they come in, so that they wait at the door for
 * it. Those who leave have to be gone, up to a few. After a second without any place the
 * visitor is sent away. */
static void find_place(Server *server) {
    double end = now_in_seconds() + 1;
    pthread_mutex_lock(&server->lock);
    while (server->leaving > server->places / 4 ||
           !(server->connections < server->places || make_room(server))) {
        if (now_in_seconds() > end) {
            break;
        }
        struct timespec limit;
        clock_gettime(CLOCK_REALTIME, &limit);
        limit.tv_nsec += 10 * 1000 * 1000;
        limit.tv_sec += limit.tv_nsec / 1000000000;
        limit.tv_nsec %= 1000000000;
        pthread_cond_timedwait(&server->has_left, &server->lock, &limit);
    }
    pthread_mutex_unlock(&server->lock);
}

static void listen_for_the_end(void) {
    if (pipe(end_pipe) != 0) {
        end_pipe[0] = -1;
        return;
    }
    for (int at = 0; at < 2; at++) {
        fcntl(end_pipe[at], F_SETFD, FD_CLOEXEC);
        fcntl(end_pipe[at], F_SETFL, O_NONBLOCK);
    }
    static const int signals[] = {SIGTERM, SIGINT};
    for (int at = 0; at < 2; at++) {
        struct sigaction before;
        /* A second one ends the program right away. */
        struct sigaction now = {.sa_flags = (int)SA_RESETHAND | SA_RESTART};
        now.sa_handler = hear_the_end;
        sigemptyset(&now.sa_mask);
        if (sigaction(signals[at], NULL, &before) == 0 && !(before.sa_flags & SA_SIGINFO) &&
            before.sa_handler == SIG_DFL) {
            sigaction(signals[at], &now, NULL);
        }
    }
}

/* Until all visitors have left, or for so many seconds. This needs the lock. */
static void wait_for_all(Server *server, int seconds) {
    struct timespec limit;
    clock_gettime(CLOCK_REALTIME, &limit);
    limit.tv_sec += seconds;
    int waited = 0;
    while (server->newest != NULL && waited != ETIMEDOUT) {
        waited = pthread_cond_timedwait(&server->has_left, &server->lock, &limit);
    }
}

/* Nobody new comes in, those who only sit there leave, and the others get their answers. */
static void end_visits(Server *server) {
    for (int at = 0; at < server->count; at++) {
        close(server->sockets[at]);
    }
    pthread_mutex_lock(&server->lock);
    __atomic_store_n(&server->ends, true, __ATOMIC_SEQ_CST);
    for (Connection *at = server->newest; at != NULL; at = at->older) {
        if (!at->leaves && __atomic_load_n(&at->waits_since, __ATOMIC_SEQ_CST) != 0 &&
            !__atomic_load_n(&at->has_started, __ATOMIC_SEQ_CST)) {
            shutdown(at->socket, SHUT_RD);
        }
    }
    pthread_cond_broadcast(&server->has_request);
    /* A visitor alone can't keep the program from ending as it should. Only an answer that the
     * program is still working on can. */
    wait_for_all(server, SECONDS_TO_SEND);
    for (Connection *at = server->newest; at != NULL; at = at->older) {
        if (!at->leaves && __atomic_load_n(&at->waits_since, __ATOMIC_SEQ_CST) != 0) {
            shutdown(at->socket, SHUT_RD);
        }
    }
    wait_for_all(server, SECONDS_TO_GET - SECONDS_TO_SEND);
    for (Connection *at = server->newest; at != NULL; at = at->older) {
        if (!at->leaves && at->answered) {
            shutdown(at->socket, SHUT_RDWR);
        }
    }
    wait_for_all(server, SECONDS_TO_END - SECONDS_TO_GET);
    bool is_over = server->newest == NULL;
    pthread_mutex_unlock(&server->lock);
    if (!is_over) {
        fflush(stdout);
        fprintf(stderr, "The program was told to end, and some answers took longer than %d "
                        "seconds. Those visitors got none.\n", SECONDS_TO_END);
        _exit(128 + (int)end_signal);
    }
}

static void *accept_visitors(void *given) {
    Server *server = given;
    struct pollfd polled[MOST_ADDRESSES + 1];
    for (int at = 0; at < server->count; at++) {
        polled[at] = (struct pollfd){.fd = server->sockets[at], .events = POLLIN};
    }
    polled[server->count] = (struct pollfd){.fd = end_pipe[0], .events = POLLIN};
    for (;;) {
        if (poll(polled, (nfds_t)server->count + 1, -1) < 0) {
            continue;
        }
        if (polled[server->count].revents != 0) {
            end_visits(server);
            return NULL;
        }
        for (int at = 0; at < server->count; at++) {
            if (polled[at].revents == 0) {
                continue;
            }
            find_place(server);
            struct sockaddr_storage from = {0};
            socklen_t size = sizeof from;
            int socket = accept(server->sockets[at], (struct sockaddr *)&from, &size);
            if (socket >= 0) {
                welcome(server, socket, &from);
            } else if (errno == EMFILE || errno == ENFILE || errno == ENOMEM) {
                /* Some others have to leave first. */
                pthread_mutex_lock(&server->lock);
                make_room(server);
                pthread_mutex_unlock(&server->lock);
                struct timespec moment = {.tv_nsec = 5 * 1000 * 1000};
                nanosleep(&moment, NULL);
            }
        }
    }
    return NULL;
}

/* Takes "localhost:8080" apart and looks it up. Gives the reason if that isn't
 * possible, and `port` for an address without one. */
static struct addrinfo *look_up(const Text *address, const char *port, bool serves, Text *reason) {
    char *name = resize(NULL, address->length + 1);
    memcpy(name, address->letters, (size_t)address->length);
    name[address->length] = '\0';
    char *colon = strrchr(name, ':');
    char *host = name;
    /* An address such as [::1]:8080 has colons of its own. */
    if (colon != NULL && strchr(colon, ']') == NULL) {
        *colon = '\0';
        port = colon + 1;
    }
    size_t length = strlen(host);
    if (length >= 2 && host[0] == '[' && host[length - 1] == ']') {
        host[length - 1] = '\0';
        host++;
    }
    struct addrinfo *found = NULL;
    bool is_right = *host != '\0' && port != NULL && *port != '\0' &&
                    port[strspn(port, "0123456789")] == '\0' && strlen(port) <= 5 &&
                    atoi(port) <= 65535;
    if (!is_right) {
        char shown[256];
        snprintf(shown, sizeof shown, "%.*s", address->length < 200 ? (int)address->length : 200,
                 address->letters);
        refuse(reason, "", shown, " isn't an address. It has to look like \"localhost:8080\".");
    } else {
        struct addrinfo wanted = {.ai_socktype = SOCK_STREAM, .ai_flags = serves ? AI_PASSIVE : 0};
        int error = getaddrinfo(host, port, &wanted, &found);
        if (error != 0) {
            found = NULL;
            refuse(reason, "Nothing on the network is called ", host, ".");
        }
    }
    release(name);
    return found;
}

bool flowt_net_listen(int64_t *result, Text *reason, const Text *address) {
    struct addrinfo *found = look_up(address, NULL, true, reason);
    if (found == NULL) {
        return true;
    }
#ifdef __GLIBC__
    /* Large pieces, such as uploads, go back to the system right away. Otherwise each thread
     * would keep some for good. */
    mallopt(M_MMAP_THRESHOLD, 1 << 20);
#endif
    Server *server = (Server *)resize(NULL, sizeof *server);
    *server = (Server){.count = 0};
    pthread_mutex_init(&server->lock, NULL);
    pthread_cond_init(&server->has_request, NULL);
    pthread_cond_init(&server->has_left, NULL);
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, listen_for_the_end);
    server->places = count_places();
    int error = 0;
    for (struct addrinfo *at = found; at != NULL && server->count < MOST_ADDRESSES;
         at = at->ai_next) {
        int new = socket(at->ai_family, SOCK_STREAM, 0);
        if (new < 0) {
            error = errno;
            continue;
        }
        fcntl(new, F_SETFD, FD_CLOEXEC);
        int yes = 1;
        setsockopt(new, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
        if (at->ai_family == AF_INET6) {
            setsockopt(new, IPPROTO_IPV6, IPV6_V6ONLY, &yes, sizeof yes);
        }
        if (bind(new, at->ai_addr, at->ai_addrlen) != 0 || listen(new, 1024) != 0) {
            /* Not every computer has every kind of address, but a port that
             * someone else uses is an error. */
            error = error == EADDRINUSE ? error : errno;
            close(new);
            continue;
        }
        server->sockets[server->count++] = new;
    }
    freeaddrinfo(found);
    if (server->count > 0 && error != EADDRINUSE) {
        error = pthread_create(&server->welcomes, NULL, accept_visitors, server);
        if (error == 0) {
            *result = (int64_t)(intptr_t)server;
            return false;
        }
    }
    for (int at = 0; at < server->count; at++) {
        close(server->sockets[at]);
    }
    release(server);
    char shown[256];
    snprintf(shown, sizeof shown, "%.*s", address->length < 200 ? (int)address->length : 200,
             address->letters);
    if (error == EADDRINUSE) {
        return refuse(reason, "Another program already uses ", shown, ".");
    }
    if (error == EACCES) {
        return refuse(reason, "The system doesn't let this program use ", shown,
                      ". Ports below 1024 often need more rights.");
    }
    return refuse(reason, "This program can't use ", shown, " on this computer.");
}

typedef struct {
    int64_t connection;
    Text head;
    List body;
    Text visitor;
} Incoming;

/* Waits for the next request. The connection is 0 if there won't be one any more, because the
 * program was told to end. */
void flowt_net_next(Incoming *result, int64_t server_number) {
    Server *server = (Server *)(intptr_t)server_number;
    /* Whoever looks at the output should see what happened so far. */
    fflush(stdout);
    pthread_mutex_lock(&server->lock);
    while (server->first == NULL && !(server->ends && server->newest == NULL)) {
        pthread_cond_wait(&server->has_request, &server->lock);
    }
    Connection *connection = server->first;
    if (connection == NULL) {
        pthread_mutex_unlock(&server->lock);
        *result = (Incoming){0};
        flowt_text_start(&result->head);
        flowt_text_start(&result->visitor);
        return;
    }
    server->first = connection->next;
    if (server->first == NULL) {
        server->last = NULL;
    }
    pthread_mutex_unlock(&server->lock);
    copy_letters(&result->head, connection->input.letters, (int64_t)connection->head);
    list_of_bytes(&result->body, connection->input.letters + connection->head,
                  (int64_t)connection->body);
    copy_letters(&result->visitor, connection->visitor, (int64_t)strlen(connection->visitor));
    Visit *visit = (Visit *)resize(NULL, sizeof *visit);
    *visit = (Visit){server, connection};
    result->connection = (int64_t)(intptr_t)visit;
}

/* After the last request. */
void flowt_net_end(int64_t server_number) {
    Server *server = (Server *)(intptr_t)server_number;
    pthread_join(server->welcomes, NULL);
    pthread_cond_destroy(&server->has_left);
    pthread_cond_destroy(&server->has_request);
    pthread_mutex_destroy(&server->lock);
    release(server);
}

#ifdef FLOWT_GUARDED
/* The step of an answer, written in Flowt. It gets what the answers can change,
 * if there is something, and the function of the program. */
typedef void Step(void *result, const Incoming *incoming, const void *answer);
typedef void StepWith(void *result, const Incoming *incoming, void *state, const void *answer);

/* What an answer to a visitor leaves behind, whether it stopped or not. */
static void finish_answer(void) {
#ifdef FLOWT_DATABASE
    leave_all_databases();
#endif
}

/* Works out an answer. If that stops, everything goes back that it had taken,
 * and this fails. The step only changes what is its own, so nothing else can
 * be left half done. */
static __attribute__((noinline)) bool guarded(void *result, Text *reason, Step *step,
                                              StepWith *step_with, const Incoming *incoming,
                                              void *state, const void *answer) {
    char shown[256];
    Text line;
    flowt_text_start(&line);
    flowt_web_shown(&incoming->head, &line);
    snprintf(shown, sizeof shown, "%.*s", (int)line.length, line.letters);
    flowt_text_free(&line);
    WayOut mine;
    busy_with = shown;
    way_out = &mine;
    if (REMEMBER(mine) == 0) {
        if (step != NULL) {
            step(result, incoming, answer);
        } else {
            step_with(result, incoming, state, answer);
        }
        way_out = NULL;
        clear(&taken, true);
        finish_answer();
        return false;
    }
    leave_all_shared();
    way_out = NULL;
    clear(&taken, false);
    finish_answer();
    flowt_text_start(reason);
    return true;
}

bool flowt_net_guarded(void *result, Text *reason, Step *step, const Incoming *incoming,
                       const void *answer) {
    return guarded(result, reason, step, NULL, incoming, NULL, answer);
}

bool flowt_net_guarded_with(void *result, Text *reason, StepWith *step, const Incoming *incoming,
                            void *state, const void *answer, int64_t size, const void *functions) {
    (void)size;
    (void)functions;
    return guarded(result, reason, NULL, step, incoming, state, answer);
}

/* The same for something that no answer changes. */
bool flowt_net_guarded_sharing(void *result, Text *reason, StepWith *step, const Incoming *incoming,
                               const void *shared, const void *answer, int64_t size,
                               const void *functions) {
    (void)size;
    (void)functions;
    return guarded(result, reason, NULL, step, incoming, (void *)shared, answer);
}
#endif

static const char *status_words(int64_t status) {
    switch (status) {
    case 200: return "OK";
    case 201: return "Created";
    case 204: return "No Content";
    case 206: return "Partial Content";
    case 301: return "Moved Permanently";
    case 302: return "Found";
    case 303: return "See Other";
    case 304: return "Not Modified";
    case 400: return "Bad Request";
    case 401: return "Unauthorized";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 409: return "Conflict";
    case 413: return "Content Too Large";
    case 416: return "Range Not Satisfiable";
    case 422: return "Unprocessable Content";
    case 429: return "Too Many Requests";
    case 500: return "Internal Server Error";
    case 503: return "Service Unavailable";
    default: return "Status";
    }
}

static void add_or_stop(bool works) {
    if (!works) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
}

/* Takes the headers of the program over, each on a line. */
static void take_headers(Bytes *into, const Text *headers) {
    Text lines;
    flowt_text_start(&lines);
    flowt_web_headers(headers, &lines);
    add_or_stop(add_bytes(into, lines.letters, (size_t)lines.length));
    flowt_text_free(&lines);
}

/* Hands the answer to the thread of the connection. Instead of a body it can have a part of a
 * file, which that thread closes. */
static void reply(int64_t visit_number, int64_t status, const Text *headers, const char *body,
                  int64_t length, int file, int64_t start) {
    Visit *visit = (Visit *)(intptr_t)visit_number;
    Server *server = visit->server;
    Connection *connection = visit->connection;
    release(visit);
    /* The thread waits until `answered`, so nobody else uses this now. */
    Bytes *answer = &connection->output;
    status = status < 200 || status > 599 ? 500 : status;
    char line[128];
    snprintf(line, sizeof line, "HTTP/1.1 %d %s\r\n", (int)status, status_words(status));
    bool works = add_string(answer, line);
    take_headers(answer, headers);
    bool has_body = status != 204 && status != 304;
    if (has_body) {
        snprintf(line, sizeof line, "Content-Length: %lld\r\n", (long long)length);
        works = works && add_string(answer, line);
    }
    connection->answer_head = answer->length;
    bool only_head = connection->head >= 5 && memcmp(connection->input.letters, "HEAD ", 5) == 0;
    if (file >= 0) {
        connection->file = file;
        connection->file_start = start;
        connection->file_length = has_body && !only_head ? length : 0;
    } else if (has_body && !only_head && length > 0) {
        works = works && add_bytes(answer, body, (size_t)length);
    }
    if (!works) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    pthread_mutex_lock(&server->lock);
    connection->answered = true;
    pthread_cond_signal(&connection->wake);
    pthread_mutex_unlock(&server->lock);
}

void flowt_net_reply(int64_t visit_number, int64_t status, const Text *headers, const Text *body) {
    reply(visit_number, status, headers, body->letters, body->length, -1, 0);
}

void flowt_net_reply_bytes(int64_t visit_number, int64_t status, const Text *headers,
                           const List *body) {
    reply(visit_number, status, headers, (const char *)body->items, body->count, -1, 0);
}

/* Sends a part of a file. Does nothing and returns false if the file can't be read, or isn't
 * that long any more. */
bool flowt_net_reply_file(int64_t visit_number, int64_t status, const Text *headers,
                          const Text *path, int64_t start, int64_t length) {
    char name[PATH_MAX + 1];
    if (system_path(name, path) != 0) {
        return false;
    }
    int file = open(name, O_RDONLY | O_CLOEXEC | O_NONBLOCK);
    if (file < 0) {
        return false;
    }
    struct stat about;
    if (fstat(file, &about) != 0 || !S_ISREG(about.st_mode) || about.st_size < start + length) {
        close(file);
        return false;
    }
    reply(visit_number, status, headers, NULL, length, file, start);
    return true;
}

/* From now on the lines of this thread are shown right away. Its loop never
 * ends, so they would never have their turn. */
void flowt_net_own_threads(void) {
#ifdef FLOWT_PARALLEL
    has_own_threads = true;
#endif
}

void flowt_net_show_lines(void) {
#ifdef FLOWT_PARALLEL
    shows_lines = true;
#endif
}

/* Asking */

/* What a site answered. The body can be anything, such as a picture. */
typedef struct {
    Text head;
    List body;
} Answer;

/* A request, and the parts of its address. "https://site:443/path?a=1" has the
 * site "site:443". */
typedef struct {
    const char *method;
    const char *address;
    const char *site;
    const char *path;
    /* Whole lines, with their ends. */
    Bytes headers;
    const char *body;
    int64_t body_length;
} Asked;

static char *new_string(const char *letters, size_t length) {
    char *copy = resize(NULL, (int64_t)length + 1);
    memcpy(copy, letters, length);
    copy[length] = '\0';
    return copy;
}

static char *string_of(const Text *text) {
    return new_string(text->letters, (size_t)text->length);
}

static int connect_to(const struct addrinfo *found) {
    for (; found != NULL; found = found->ai_next) {
        int new = socket(found->ai_family, SOCK_STREAM, 0);
        if (new < 0) {
            continue;
        }
        prepare(new);
        if (connect(new, found->ai_addr, found->ai_addrlen) == 0) {
            return new;
        }
        close(new);
    }
    return -1;
}

/* Reads a whole answer, and says how much of it is the head. */
static bool read_answer(int socket, const Asked *asked, Bytes *input, size_t *head,
                        Text *reason) {
    int64_t length = -1;
    bool in_chunks = false;
    for (;;) {
        if (*head == 0 && (*head = find_head(input)) > 0) {
            List first = first_bytes(input, *head);
            MessageHead about = {0};
            flowt_web_answer(&first, MOST_ANSWER, &about);
            if (about.status >= 100 && about.status < 200) {
                /* Only news about the answer, which comes after it. */
                memmove(input->letters, input->letters + *head, input->length - *head);
                input->length -= *head;
                *head = 0;
                continue;
            }
            bool only_head = strcmp(asked->method, "HEAD") == 0;
            if (about.refusal != 0 && !only_head) {
                return refuse(reason, "What ", asked->site, " sends is too large.");
            }
            in_chunks = about.in_chunks && !only_head;
            length = only_head ? 0 : about.body;
        }
        if (*head > 0 && length >= 0 && input->length >= *head + (size_t)length) {
            break;
        }
        if (input->length > MOST_ANSWER) {
            return refuse(reason, "What ", asked->site, " sends is too large.");
        }
        errno = 0;
        if (!receive(socket, input)) {
            if (*head > 0 && length < 0 && errno == 0) {
                break;
            }
            return refuse(reason, "", asked->site, " stopped before its answer was complete.");
        }
    }
    if (length >= 0) {
        input->length = *head + (size_t)length;
    }
    if (in_chunks) {
        List all = first_bytes(input, input->length);
        int64_t end = flowt_web_join(&all, (int64_t)*head, MOST_ANSWER);
        if (end < 0) {
            return refuse(reason, "", asked->site, " stopped before its answer was complete.");
        }
        input->length = (size_t)end;
    }
    return false;
}

/* "http://", on a plain socket. */
static bool ask_openly(const Asked *asked, Bytes *input, size_t *head, Text *reason) {
    Text site = {asked->site, (int64_t)strlen(asked->site), 0};
    struct addrinfo *found = look_up(&site, "80", false, reason);
    if (found == NULL) {
        return true;
    }
    int socket = connect_to(found);
    freeaddrinfo(found);
    if (socket < 0) {
        return refuse(reason, "", asked->site, " doesn't answer.");
    }
    Bytes request = {0};
    bool works = add_string(&request, asked->method) && add_string(&request, " ") &&
                 add_string(&request, asked->path) && add_string(&request, " HTTP/1.1\r\n");
    static const char *const usual[][2] = {
        {"host", "Host: "}, {"user-agent", "User-Agent: flowt"}, {"accept", "Accept: */*"}};
    for (int at = 0; at < 3; at++) {
        if (!has_header(&asked->headers, usual[at][0])) {
            works = works && add_string(&request, usual[at][1]) &&
                    add_string(&request, at == 0 ? asked->site : "") &&
                    add_string(&request, "\r\n");
        }
    }
    if (asked->headers.length > 0) {
        works = works && add_bytes(&request, asked->headers.letters, asked->headers.length);
    }
    bool sends = asked->body_length > 0 || strcmp(asked->method, "POST") == 0 ||
                 strcmp(asked->method, "PUT") == 0 || strcmp(asked->method, "PATCH") == 0;
    if (sends) {
        char line[64];
        snprintf(line, sizeof line, "Content-Length: %lld\r\n", (long long)asked->body_length);
        works = works && add_string(&request, line);
    }
    works = works && add_string(&request, "Connection: close\r\n\r\n");
    if (asked->body_length > 0) {
        works = works && add_bytes(&request, asked->body, (size_t)asked->body_length);
    }
    add_or_stop(works);
    bool failed;
    if (send_all(socket, request.letters, request.length)) {
        failed = read_answer(socket, asked, input, head, reason);
    } else {
        failed = refuse(reason, "", asked->site, " ended the connection.");
    }
    close(socket);
    free(request.letters);
    return failed;
}

/* "https://" goes through libcurl, which is on nearly every computer and gets
 * its security updates from the system. A program only needs it once it asks
 * for such an address, so it is opened then. Its numbers never change. */
enum {
    CURL_URL = 10002,
    CURL_WRITE_TO = 10001,
    CURL_WRITE = 20011,
    CURL_BODY = 10015,
    CURL_BODY_LENGTH = 30120,
    CURL_AGENT = 10018,
    CURL_SLOW_LIMIT = 19,
    CURL_SLOW_TIME = 20,
    CURL_HEADERS = 10023,
    CURL_HEAD_TO = 10029,
    CURL_HEAD = 20079,
    CURL_METHOD = 10036,
    CURL_WITHOUT_BODY = 44,
    CURL_CERTIFICATES = 10065,
    CURL_CONNECT_TIME = 78,
    CURL_WITHOUT_SIGNALS = 99,
    CURL_PROTOCOLS = 181,
    CURL_ONLY_HTTPS = 2,
    CURL_ONLY_MAIL = 3 << 16,
    CURL_MAIL_FROM = 10186,
    CURL_MAIL_TO = 10187,
    CURL_USER = 10173,
    CURL_PASSWORD = 10174,
    CURL_SAFETY = 119,
    CURL_SAFE_OR_NOT_AT_ALL = 3,
    CURL_UPLOAD = 46,
    CURL_READ = 20012,
    CURL_READ_FROM = 10009,
    CURL_UPLOAD_LENGTH = 30115,
    CURL_WHOLE_TIME = 13,
    CURL_WORDS = 10010,
    CURL_WORDS_ROOM = 256,
    CURL_EVERYTHING = 3,
    CURL_TALKS = 41,
    CURL_TALK = 20094,
    CURL_TALK_TO = 10095,
};

static struct {
    int (*start)(long parts);
    void *(*new)(void);
    int (*set)(void *request, int option, ...);
    int (*perform)(void *request);
    void (*free)(void *request);
    void *(*add_header)(void *list, const char *line);
    void (*free_headers)(void *list);
    bool works;
} curl;

static void open_curl(void) {
    static const char *const names[] = {
        "libcurl.so.4",
        "libcurl-gnutls.so.4",
        "libcurl-nss.so.4",
        "/usr/lib/libcurl.4.dylib",
        "libcurl.4.dylib",
    };
    void *library = NULL;
    for (size_t at = 0; library == NULL && at < sizeof names / sizeof *names; at++) {
        library = dlopen(names[at], RTLD_NOW | RTLD_LOCAL);
    }
    if (library == NULL) {
        return;
    }
    const struct {
        void *function;
        const char *name;
    } functions[] = {
        {&curl.start, "curl_global_init"},          {&curl.new, "curl_easy_init"},
        {&curl.set, "curl_easy_setopt"},            {&curl.perform, "curl_easy_perform"},
        {&curl.free, "curl_easy_cleanup"},          {&curl.add_header, "curl_slist_append"},
        {&curl.free_headers, "curl_slist_free_all"},
    };
    for (size_t at = 0; at < sizeof functions / sizeof *functions; at++) {
        void *found = dlsym(library, functions[at].name);
        if (found == NULL) {
            return;
        }
        memcpy(functions[at].function, &found, sizeof found);
    }
    curl.works = curl.start(CURL_EVERYTHING) == 0;
}

typedef struct {
    Bytes head;
    Bytes body;
    bool is_too_large;
} Arrived;

static size_t take_head(char *letters, size_t size, size_t count, void *given) {
    Arrived *arrived = (Arrived *)given;
    size_t length = size * count;
    if (length >= 5 && memcmp(letters, "HTTP/", 5) == 0) {
        /* The head before this one only had news about the answer. */
        arrived->head.length = 0;
    } else if (find_head(&arrived->head) > 0) {
        return length;
    }
    arrived->is_too_large = arrived->head.length + length > MOST_BODY;
    return !arrived->is_too_large && add_bytes(&arrived->head, letters, length) ? length : 0;
}

static size_t take_body(char *letters, size_t size, size_t count, void *given) {
    Arrived *arrived = (Arrived *)given;
    size_t length = size * count;
    arrived->is_too_large = arrived->body.length + length > MOST_ANSWER;
    return !arrived->is_too_large && add_bytes(&arrived->body, letters, length) ? length : 0;
}

/* What went wrong, for the numbers that libcurl gives. */
static bool refuse_curl(int error, const Asked *asked, bool is_too_large, Text *reason) {
    const char *site = asked->site;
    if (is_too_large) {
        return refuse(reason, "What ", site, " sends is too large.");
    }
    switch (error) {
    case 3: return refuse(reason, "", asked->address, " isn't an address.");
    case 5: return refuse(reason, "The proxy on the way to ", site, " can't be found.");
    case 6: return refuse(reason, "Nothing on the network is called ", site, ".");
    case 7: return refuse(reason, "", site, " doesn't answer.");
    case 28: return refuse(reason, "", site, " took too long to answer.");
    case 35: return refuse(reason, "", site, " doesn't answer to https://.");
    case 60:
        return refuse(reason, "", site,
                      " can't prove that it is the real one. Its certificate isn't right.");
    case 77:
        return refuse(reason, "This computer has no list of certificates to check ", site,
                      " with.");
    case 18:
    case 52:
    case 55:
    case 56:
    case 92:
        return refuse(reason, "", site, " stopped before its answer was complete.");
    default: {
        char after[64];
        snprintf(after, sizeof after, " failed, with the number %d of libcurl.", error);
        return refuse(reason, "Asking ", site, after);
    }
    }
}

static bool ask_safely(const Asked *asked, Bytes *input, size_t *head, Text *reason) {
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    pthread_once(&once, open_curl);
    if (!curl.works) {
        return refuse(reason, "Opening ", asked->address,
                      " needs libcurl. Install it, for example with \"sudo apt install curl\".");
    }
    void *request = curl.new();
    add_or_stop(request != NULL);
    Arrived arrived = {.is_too_large = false};
    void *headers = NULL;
    /* libcurl adds these two by itself, unless they are here without a value. */
    static const char *const without[] = {"Expect:", "Content-Type:"};
    for (int at = 0; at < 2; at++) {
        if (at == 0 || !has_header(&asked->headers, "content-type")) {
            headers = curl.add_header(headers, without[at]);
            add_or_stop(headers != NULL);
        }
    }
    for (size_t from = 0; from < asked->headers.length;) {
        const char *line = asked->headers.letters + from;
        size_t length = (size_t)((const char *)memchr(line, '\r', asked->headers.length - from) -
                                 line);
        from += length + 2;
        char *copy = new_string(line, length);
        /* A header without a value ends with ";" here. */
        size_t end = length;
        while (end > 0 && copy[end - 1] == ' ') {
            end--;
        }
        if (end > 0 && copy[end - 1] == ':' && memchr(copy, ':', end - 1) == NULL) {
            copy[end - 1] = ';';
            copy[end] = '\0';
        }
        void *longer = curl.add_header(headers, copy);
        add_or_stop(longer != NULL);
        headers = longer;
        release(copy);
    }
    curl.set(request, CURL_URL, asked->address);
    curl.set(request, CURL_PROTOCOLS, (long)CURL_ONLY_HTTPS);
    curl.set(request, CURL_WITHOUT_SIGNALS, 1L);
    curl.set(request, CURL_CONNECT_TIME, (long)SECONDS_TO_WAIT);
    curl.set(request, CURL_SLOW_LIMIT, 1L);
    curl.set(request, CURL_SLOW_TIME, (long)SECONDS_TO_WAIT);
    curl.set(request, CURL_AGENT, "flowt");
    curl.set(request, CURL_HEAD, take_head);
    curl.set(request, CURL_HEAD_TO, &arrived);
    curl.set(request, CURL_WRITE, take_body);
    curl.set(request, CURL_WRITE_TO, &arrived);
    /* Certificates that the system doesn't know, such as those of a company. */
    const char *certificates = getenv("FLOWT_CERTIFICATES");
    if (certificates != NULL && *certificates != '\0') {
        curl.set(request, CURL_CERTIFICATES, certificates);
    }
    bool sends = asked->body_length > 0 || strcmp(asked->method, "POST") == 0 ||
                 strcmp(asked->method, "PUT") == 0 || strcmp(asked->method, "PATCH") == 0;
    if (strcmp(asked->method, "HEAD") == 0) {
        curl.set(request, CURL_WITHOUT_BODY, 1L);
    } else if (sends) {
        curl.set(request, CURL_BODY, asked->body_length == 0 ? "" : asked->body);
        curl.set(request, CURL_BODY_LENGTH, (int64_t)asked->body_length);
    }
    curl.set(request, CURL_METHOD, asked->method);
    curl.set(request, CURL_HEADERS, headers);
    int error = curl.perform(request);
    curl.free(request);
    curl.free_headers(headers);
    bool failed = false;
    if (error != 0) {
        failed = refuse_curl(error, asked, arrived.is_too_large, reason);
    } else {
        *head = arrived.head.length;
        *input = arrived.head;
        arrived.head = (Bytes){0};
        if (arrived.body.length > 0) {
            add_or_stop(add_bytes(input, arrived.body.letters, arrived.body.length));
        }
    }
    free(arrived.head.letters);
    free(arrived.body.letters);
    return failed;
}

/* Sends one request, and reads the whole answer. */
bool flowt_net_ask(Answer *result, Text *reason, const Text *method, const Text *address,
                   const Text *headers, const List *body) {
    for (int64_t at = 0; at < address->length; at++) {
        unsigned char letter = (unsigned char)address->letters[at];
        if (letter <= 0x20 || letter == 0x7F) {
            return refuse(reason, "", "An address", " can't have spaces in it. Write %20 instead.");
        }
    }
    bool is_method = method->length > 0 && method->length < 32;
    for (int64_t at = 0; is_method && at < method->length; at++) {
        is_method = method->letters[at] >= 'A' && method->letters[at] <= 'Z';
    }
    if (!is_method) {
        return refuse(reason, "", "The method",
                      " of a request is one word in capital letters, such as \"POST\".");
    }
    char *whole = string_of(address);
    bool is_safe = strncmp(whole, "https://", 8) == 0;
    if (!is_safe && strncmp(whole, "http://", 7) != 0) {
        refuse(reason, "", whole, " doesn't start with http:// or https://.");
        release(whole);
        return true;
    }
    /* What comes after a "#" is only for whoever reads the page. */
    whole[strcspn(whole, "#")] = '\0';
    const char *site = whole + (is_safe ? 8 : 7);
    size_t length = strcspn(site, "/?");
    char *name = new_string(site, length);
    char *path = new_string("/", 1);
    if (site[length] != '\0') {
        size_t size = strlen(site + length);
        bool has_slash = site[length] == '/';
        path = resize(path, (int64_t)size + 2);
        memcpy(path + (has_slash ? 0 : 1), site + length, size + 1);
    }
    char *verb = string_of(method);
    Asked asked = {verb, whole, name, path, {0}, body->items, body->count};
    take_headers(&asked.headers, headers);
    Bytes input = {0};
    size_t head = 0;
    bool failed = is_safe ? ask_safely(&asked, &input, &head, reason)
                          : ask_openly(&asked, &input, &head, reason);
    if (!failed && !is_text(input.letters, (int64_t)head)) {
        failed = refuse(reason, "What ", name, " sent isn't text.");
    }
    if (!failed) {
        copy_letters(&result->head, input.letters, (int64_t)head);
        list_of_bytes(&result->body, input.letters + head, (int64_t)(input.length - head));
    }
    free(input.letters);
    free(asked.headers.letters);
    release(verb);
    release(path);
    release(name);
    release(whole);
    return failed;
}

/* Emails */

typedef struct {
    const char *letters;
    size_t left;
} Page;

static size_t give_page(char *to, size_t size, size_t count, void *given) {
    Page *page = given;
    size_t length = size * count < page->left ? size * count : page->left;
    memcpy(to, page->letters, length);
    page->letters += length;
    page->left -= length;
    return length;
}

/* What was said last between this program and the server: for whom the email should be, if
 * that was it, and why the server refused something. */
typedef struct {
    char receiver[320];
    char refusal[512];
    /* For whom that was. After it, some versions of libcurl still say something. */
    char refused[320];
} Talk;

static void copy_words(char *to, size_t room, const char *from, size_t length) {
    length = length < room ? length : room - 1;
    memcpy(to, from, length);
    to[length] = '\0';
}

static int hear_talk(void *request, int kind, char *words, size_t length, void *given) {
    (void)request;
    Talk *talk = given;
    enum { FROM_SERVER = 1, TO_SERVER = 2 };
    static const char start[] = "RCPT TO:<";
    const size_t size = sizeof start - 1;
    if (kind == TO_SERVER) {
        bool names_one = length > size && memcmp(words, start, size) == 0;
        copy_words(talk->receiver, sizeof talk->receiver, words + size,
                   names_one ? strcspn(words + size, ">\r") : 0);
    } else if (kind == FROM_SERVER && length > 3 && (words[0] == '4' || words[0] == '5')) {
        while (length > 0 && strchr("\r\n. ", words[length - 1]) != NULL) {
            length--;
        }
        copy_words(talk->refusal, sizeof talk->refusal, words, length);
        memcpy(talk->refused, talk->receiver, sizeof talk->refused);
    }
    return 0;
}

static bool refuse_mail(int error, const char *host, const char *words, const Talk *talk,
                        Text *reason) {
    switch (error) {
    case 6: return refuse(reason, "Nothing on the network is called ", host, ".");
    case 7: return refuse(reason, "", host, " doesn't answer.");
    case 28: return refuse(reason, "", host, " took too long to answer.");
    case 35: return refuse(reason, "", host, " doesn't answer to a safe connection.");
    case 60:
        return refuse(reason, "", host,
                      " can't prove that it is the real one. Its certificate isn't right.");
    case 64:
        return refuse(reason, "", host,
                      " has no safe connection, so the email wasn't sent. It would go over the "
                      "network for all to read.");
    case 67: return refuse(reason, "", host, " doesn't take this name and password.");
    case 77: return refuse(reason, "", "The file with certificates", " can't be read.");
    default: break;
    }
    flowt_text_start(reason);
    add_words(reason, host);
    if (*talk->refused != '\0') {
        add_words(reason, " doesn't take emails for ");
        add_words(reason, talk->refused);
    } else {
        add_words(reason, " didn't take the email");
    }
    words = *talk->refusal != '\0' ? talk->refusal : words;
    if (*words != '\0' && is_text(words, (int64_t)strlen(words))) {
        add_words(reason, ": ");
        add_words(reason, words);
    }
    add_words(reason, ".");
    return true;
}

/* Hands an email to a server. The receivers are lines. Only a server on this computer gets it
 * without a safe connection. */
bool flowt_net_mail(Text *reason, const Text *page, const Text *sender, const Text *receivers,
                    const Text *server, const Text *name, const Text *password) {
    static pthread_once_t once = PTHREAD_ONCE_INIT;
    char *host = string_of(server);
    char *colon = strrchr(host, ':');
    const char *port = colon == NULL ? "587" : colon + 1;
    size_t length = colon == NULL ? strlen(host) : (size_t)(colon - host);
    bool is_right = length > 0 && *port != '\0' && strspn(port, "0123456789") == strlen(port) &&
                    strlen(port) <= 5 && strcspn(host, "/@?# \t\r\n%\\") == strlen(host);
    if (!is_right) {
        refuse(reason, "", host, " isn't a server for emails. It has to look like \"smtp.farm.ca:587\".");
        release(host);
        return true;
    }
    pthread_once(&once, open_curl);
    if (!curl.works) {
        release(host);
        return refuse(reason, "", "Sending an email",
                      " needs libcurl. Install it, for example with \"sudo apt install curl\".");
    }
    bool is_here = (length == 9 && memcmp(host, "localhost", 9) == 0) ||
                   (length == 9 && memcmp(host, "127.0.0.1", 9) == 0) ||
                   (length == 5 && memcmp(host, "[::1]", 5) == 0);
    /* The server learns who asks from this, and not from the name of the computer. */
    char *from = string_of(sender);
    const char *domain = strrchr(from, '@');
    Bytes address = {0};
    bool works = add_string(&address, strcmp(port, "465") == 0 ? "smtps://" : "smtp://") &&
                 add_bytes(&address, host, length) && add_string(&address, ":") &&
                 add_string(&address, port) && add_string(&address, "/") &&
                 add_string(&address, domain == NULL ? "localhost" : domain + 1) &&
                 add_bytes(&address, "", 1);
    void *list = NULL;
    for (int64_t at = 0; works && at < receivers->length;) {
        const char *line = receivers->letters + at;
        const char *end = memchr(line, '\n', (size_t)(receivers->length - at));
        size_t size = end == NULL ? (size_t)(receivers->length - at) : (size_t)(end - line);
        char *one = new_string(line, size);
        void *longer = curl.add_header(list, one);
        release(one);
        works = longer != NULL;
        list = works ? longer : list;
        at += (int64_t)size + 1;
    }
    void *request = works ? curl.new() : NULL;
    add_or_stop(request != NULL);
    char *user = string_of(name);
    char *secret = string_of(password);
    char words[CURL_WORDS_ROOM] = "";
    Talk talk = {0};
    Page given = {page->letters, (size_t)page->length};
    curl.set(request, CURL_URL, address.letters);
    curl.set(request, CURL_PROTOCOLS, (long)CURL_ONLY_MAIL);
    curl.set(request, CURL_WITHOUT_SIGNALS, 1L);
    curl.set(request, CURL_CONNECT_TIME, (long)SECONDS_TO_WAIT);
    curl.set(request, CURL_SLOW_LIMIT, 1L);
    curl.set(request, CURL_SLOW_TIME, (long)SECONDS_TO_WAIT);
    curl.set(request, CURL_WHOLE_TIME, 10L * SECONDS_TO_WAIT);
    curl.set(request, CURL_SAFETY, is_here ? 0L : (long)CURL_SAFE_OR_NOT_AT_ALL);
    const char *certificates = getenv("FLOWT_CERTIFICATES");
    if (certificates != NULL && *certificates != '\0') {
        curl.set(request, CURL_CERTIFICATES, certificates);
    }
    if (*user != '\0') {
        curl.set(request, CURL_USER, user);
        curl.set(request, CURL_PASSWORD, secret);
    }
    curl.set(request, CURL_MAIL_FROM, from);
    curl.set(request, CURL_MAIL_TO, list);
    curl.set(request, CURL_UPLOAD, 1L);
    curl.set(request, CURL_READ, give_page);
    curl.set(request, CURL_READ_FROM, &given);
    curl.set(request, CURL_UPLOAD_LENGTH, (int64_t)page->length);
    curl.set(request, CURL_WORDS, words);
    curl.set(request, CURL_TALKS, 1L);
    curl.set(request, CURL_TALK, hear_talk);
    curl.set(request, CURL_TALK_TO, &talk);
    int error = curl.perform(request);
    curl.free(request);
    curl.free_headers(list);
    bool failed = error != 0 && refuse_mail(error, host, words, &talk, reason);
    free(address.letters);
    release(secret);
    release(user);
    release(from);
    release(host);
    return failed;
}

/* Connections of the program's own. It only has their numbers, which say where
 * a connection is in this table and which of all that were there it is. So a
 * closed one can't be mixed up with a new one. */
typedef struct {
    int socket;
    bool is_open;
    /* Somebody reads or sends at the moment. */
    bool is_busy;
    int64_t turn;
    char *name;
    /* What came, and how much of that the program already has. */
    Bytes input;
    size_t used;
} Wire;

enum { MOST_WIRES = 1024 };

static Wire wires[MOST_WIRES];
static pthread_mutex_t wires_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t wire_is_free = PTHREAD_COND_INITIALIZER;

/* These two need the lock. */
static Wire *find_wire(int64_t number) {
    Wire *wire = number < 0 ? NULL : &wires[number % MOST_WIRES];
    return wire != NULL && wire->is_open && wire->turn == number / MOST_WIRES ? wire : NULL;
}

static Wire *take_locked(int64_t number) {
    Wire *wire;
    while ((wire = find_wire(number)) != NULL && wire->is_busy) {
        pthread_cond_wait(&wire_is_free, &wires_lock);
    }
    if (wire != NULL) {
        wire->is_busy = true;
    }
    return wire;
}

/* For one thread alone, or NULL with a reason if it is closed. */
static Wire *take_wire(int64_t number, Text *reason) {
    /* Whoever looks at the output should see what happened so far. */
    fflush(stdout);
    pthread_mutex_lock(&wires_lock);
    Wire *wire = take_locked(number);
    pthread_mutex_unlock(&wires_lock);
    if (wire == NULL) {
        refuse(reason, "", "This connection", " is closed.");
    }
    return wire;
}

static void give_back(Wire *wire, bool ends) {
    pthread_mutex_lock(&wires_lock);
    wire->is_busy = false;
    if (ends) {
        close(wire->socket);
        free(wire->input.letters);
        free(wire->name);
        wire->input = (Bytes){0};
        wire->name = NULL;
        wire->is_open = false;
    }
    pthread_cond_broadcast(&wire_is_free);
    pthread_mutex_unlock(&wires_lock);
}

bool flowt_net_connect(int64_t *result, Text *reason, const Text *address) {
    struct addrinfo *found = look_up(address, NULL, false, reason);
    if (found == NULL) {
        return true;
    }
    int socket = connect_to(found);
    freeaddrinfo(found);
    /* Not from `resize`, because this stays when an answer to a visitor stops
     * with an error. */
    char *name = malloc((size_t)address->length + 1);
    add_or_stop(name != NULL);
    memcpy(name, address->letters, (size_t)address->length);
    name[address->length] = '\0';
    if (socket < 0) {
        refuse(reason, "", name, " doesn't answer.");
        free(name);
        return true;
    }
    pthread_mutex_lock(&wires_lock);
    int at = 0;
    while (at < MOST_WIRES && wires[at].is_open) {
        at++;
    }
    if (at < MOST_WIRES) {
        /* The first turn is 1, so that small numbers mean nothing. */
        wires[at] = (Wire){.socket = socket, .is_open = true, .turn = wires[at].turn + 1,
                           .name = name};
        *result = wires[at].turn * MOST_WIRES + at;
    }
    pthread_mutex_unlock(&wires_lock);
    if (at == MOST_WIRES) {
        close(socket);
        free(name);
        return refuse(reason, "", "Too many connections",
                      " are open. Close the ones that aren't needed any more.");
    }
    return false;
}

static bool send_on(Text *reason, const char *letters, int64_t length, int64_t number) {
    Wire *wire = take_wire(number, reason);
    if (wire == NULL) {
        return true;
    }
    bool failed = !send_all(wire->socket, letters, (size_t)length) &&
                  refuse(reason, "", wire->name, " doesn't take any more.");
    give_back(wire, false);
    return failed;
}

bool flowt_net_send_text(Text *reason, const Text *words, int64_t number) {
    return send_on(reason, words->letters, words->length, number);
}

bool flowt_net_send_bytes(Text *reason, const List *data, int64_t number) {
    return send_on(reason, (const char *)data->items, data->count, number);
}

/* Waits for more. After a failure, `ended` says whether nothing can come any
 * more. */
static bool wait_for_more(Wire *wire, bool *ended, Text *reason) {
    if (wire->used > 0) {
        memmove(wire->input.letters, wire->input.letters + wire->used,
                wire->input.length - wire->used);
        wire->input.length -= wire->used;
        wire->used = 0;
    }
    errno = 0;
    if (receive(wire->socket, &wire->input)) {
        return false;
    }
    *ended = errno != EAGAIN && errno != EWOULDBLOCK;
    return refuse(reason, "", wire->name,
                  *ended ? " ended the connection." : " sent nothing for 30 seconds.");
}

bool flowt_net_read_line(Text *result, Text *reason, int64_t number) {
    Wire *wire = take_wire(number, reason);
    if (wire == NULL) {
        return true;
    }
    bool failed = false;
    bool ended = false;
    size_t seen = 0;
    size_t length = 0;
    size_t whole = 0;
    while (!failed && whole == 0) {
        size_t there = wire->input.length - wire->used;
        const char *line = there == 0 ? "" : wire->input.letters + wire->used;
        const char *end = seen == there ? NULL : memchr(line + seen, '\n', there - seen);
        if (end != NULL) {
            length = (size_t)(end - line);
            whole = length + 1;
        } else if (there > MOST_BODY) {
            ended = true;
            failed = refuse(reason, "A line from ", wire->name, " is too long.");
        } else {
            seen = there;
            failed = wait_for_more(wire, &ended, reason);
            if (failed && ended && there > 0) {
                /* The last line may have no end. */
                flowt_text_free(reason);
                failed = false;
                ended = false;
                length = there;
                whole = there;
            }
        }
    }
    if (!failed) {
        const char *line = wire->input.letters + wire->used;
        wire->used += whole;
        if (length > 0 && line[length - 1] == '\r') {
            length--;
        }
        if (is_text(line, (int64_t)length)) {
            copy_letters(result, line, (int64_t)length);
        } else {
            failed = refuse(reason, "What ", wire->name, " sent isn't text.");
        }
    }
    give_back(wire, ended);
    return failed;
}

bool flowt_net_read_bytes(List *result, Text *reason, int64_t count, int64_t number) {
    if (count < 0 || count > MOST_ANSWER) {
        return refuse(reason, "", "Between 0 and 268435456 bytes", " can be read at once.");
    }
    Wire *wire = take_wire(number, reason);
    if (wire == NULL) {
        return true;
    }
    bool failed = false;
    bool ended = false;
    while (!failed && wire->input.length - wire->used < (size_t)count) {
        failed = wait_for_more(wire, &ended, reason);
    }
    if (!failed) {
        list_of_bytes(result, count == 0 ? "" : wire->input.letters + wire->used, count);
        wire->used += (size_t)count;
    }
    give_back(wire, ended);
    return failed;
}

bool flowt_net_is_open(int64_t number) {
    pthread_mutex_lock(&wires_lock);
    bool is_open = find_wire(number) != NULL;
    pthread_mutex_unlock(&wires_lock);
    return is_open;
}

void flowt_net_close(int64_t number) {
    pthread_mutex_lock(&wires_lock);
    Wire *wire = find_wire(number);
    if (wire != NULL && wire->is_busy) {
        /* This wakes whoever waits for something to come. */
        shutdown(wire->socket, SHUT_RDWR);
    }
    wire = take_locked(number);
    pthread_mutex_unlock(&wires_lock);
    if (wire != NULL) {
        give_back(wire, true);
    }
}
