/* The network, for library/network.flowt: HTTP/1.1 on plain sockets, "https://"
 * through libcurl, and connections of the program's own.
 *
 * A server has a thread for each connection, which reads whole requests and
 * sends the answers. In between a request waits in a queue until the program
 * takes it. So a slow visitor never holds up the others, and the program never
 * shares anything with these threads but the queue. */

#include <dlfcn.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <sys/socket.h>
#include <sys/time.h>

enum {
    MOST_HEAD = 64 << 10,
    MOST_BODY = 16 << 20,
    MOST_ANSWER = 256 << 20,
    MOST_CONNECTIONS = 512,
    MOST_ADDRESSES = 8,
    SECONDS_TO_WAIT = 30,
    /* Bytes of a body in each second. */
    SLOWEST_BODY = 16 << 10,
    CONNECTION_STACK = 256 << 10,
};

typedef struct {
    char *letters;
    size_t length;
    size_t room;
} Bytes;

/* A visitor. Its thread waits for `answered` after each request. */
typedef struct Connection {
    int socket;
    Bytes input;
    /* The request: how much of the input its two parts take. */
    size_t head;
    size_t body;
    /* The answer, ready to send, and how much of it comes before the empty
     * line. */
    Bytes output;
    size_t answer_head;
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
    int connections;
} Server;

/* These don't stop the program when there is no memory. One visitor who asks
 * for too much shouldn't end it for everyone. */
static bool add_bytes(Bytes *bytes, const char *letters, size_t length) {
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
    struct timeval limit = {.tv_sec = SECONDS_TO_WAIT};
    setsockopt(socket, SOL_SOCKET, SO_RCVTIMEO, &limit, sizeof limit);
    setsockopt(socket, SOL_SOCKET, SO_SNDTIMEO, &limit, sizeof limit);
    int yes = 1;
    setsockopt(socket, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof yes);
#ifdef SO_NOSIGPIPE
    setsockopt(socket, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
#endif
}

/* Where the first part of a message ends, after its empty line. 0 if it isn't
 * all there yet. */
static size_t find_head(const Bytes *input) {
    for (size_t at = 3; at < input->length; at++) {
        if (memcmp(input->letters + at - 3, "\r\n\r\n", 4) == 0) {
            return at + 1;
        }
    }
    return 0;
}

static char small_letter(char letter) {
    return letter >= 'A' && letter <= 'Z' ? (char)(letter + 32) : letter;
}

/* The value of a header, up to the end of its line, or NULL. The name is in
 * small letters, with its colon. */
static const char *find_header(const char *head, size_t length, const char *name, size_t *size) {
    size_t wanted = strlen(name);
    for (size_t at = 0; at + wanted < length; at++) {
        if (at > 0 && head[at - 1] != '\n') {
            continue;
        }
        size_t same = 0;
        while (same < wanted && small_letter(head[at + same]) == name[same]) {
            same++;
        }
        if (same < wanted) {
            continue;
        }
        size_t start = at + wanted;
        while (start < length && (head[start] == ' ' || head[start] == '\t')) {
            start++;
        }
        size_t end = start;
        while (end < length && head[end] != '\r' && head[end] != '\n') {
            end++;
        }
        *size = end - start;
        return head + start;
    }
    return NULL;
}

/* Whether the value of a header has this word in it, in any letters. */
static bool header_has(const char *head, size_t length, const char *name, const char *word) {
    size_t size;
    const char *value = find_header(head, length, name, &size);
    size_t wanted = strlen(word);
    for (size_t at = 0; value != NULL && at + wanted <= size; at++) {
        size_t same = 0;
        while (same < wanted && small_letter(value[at + same]) == word[same]) {
            same++;
        }
        if (same == wanted) {
            return true;
        }
    }
    return false;
}

/* What a name or a method can be made of. */
static bool is_token(char letter) {
    return (letter >= 'a' && letter <= 'z') || (letter >= 'A' && letter <= 'Z') ||
           (letter >= '0' && letter <= '9') ||
           (letter != '\0' && strchr("!#$%&'*+-.^_`|~", letter) != NULL);
}

/* Whether the first line of a request is "GET /page HTTP/1.1". */
static bool is_request_line(const char *line, size_t length) {
    size_t at = 0;
    while (at < length && is_token(line[at])) {
        at++;
    }
    if (at == 0 || at == length || line[at] != ' ') {
        return false;
    }
    const char *place = line + at + 1;
    size_t left = length - at - 1;
    bool is_whole = left > 8 && (memcmp(place, "http://", 7) == 0 || memcmp(place, "https://", 8) == 0);
    size_t end = 0;
    while (end < left && place[end] != ' ') {
        end++;
    }
    static const char version[] = " HTTP/1.";
    size_t size = sizeof version - 1;
    return left > 0 && (place[0] == '/' || is_whole) && left - end == size + 1 &&
           memcmp(place + end, version, size) == 0 &&
           (place[left - 1] == '0' || place[left - 1] == '1');
}

/* Whether every line before the body is one that all programs read in the same
 * way. Otherwise one of them could see two requests where another sees one. */
static bool is_plain_head(const char *head, size_t length) {
    size_t start = 0;
    bool is_first = true;
    bool has_length = false;
    while (start < length) {
        size_t end = start;
        while (end < length && head[end] != '\r' && head[end] != '\n' && head[end] != '\0') {
            end++;
        }
        if (end + 1 >= length || head[end] != '\r' || head[end + 1] != '\n') {
            return false;
        }
        if (end == start) {
            /* The empty line at the end. */
            return !is_first && end + 2 == length;
        }
        if (is_first) {
            if (!is_request_line(head, end)) {
                return false;
            }
        } else {
            size_t name = start;
            while (name < end && is_token(head[name])) {
                name++;
            }
            if (name == start || name == end || head[name] != ':') {
                return false;
            }
            size_t size;
            if (find_header(head + start, end - start + 1, "content-length:", &size) != NULL) {
                if (has_length) {
                    return false;
                }
                has_length = true;
            }
        }
        is_first = false;
        start = end + 2;
    }
    return false;
}

/* The length that a message says its body has: 0 without one, -1 if it can't be
 * read, and -2 if it is over the limit. */
static int64_t body_length(const char *head, size_t length, int64_t most) {
    size_t size;
    const char *value = find_header(head, length, "content-length:", &size);
    if (value == NULL) {
        return 0;
    }
    int64_t number = 0;
    for (size_t at = 0; at < size; at++) {
        if (value[at] < '0' || value[at] > '9') {
            return -1;
        }
        number = number > most ? number : number * 10 + (value[at] - '0');
    }
    return size == 0 ? -1 : number > most ? -2 : number;
}

/* Serving */

static void refuse_request(int socket, const char *status) {
    char answer[256];
    int length = snprintf(answer, sizeof answer,
                          "HTTP/1.1 %s\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", status);
    send_all(socket, answer, (size_t)length);
    /* What is still coming would otherwise throw the answer away. */
    shutdown(socket, SHUT_WR);
    char rest[4096];
    for (int at = 0; at < 64 && recv(socket, rest, sizeof rest, 0) > 0; at++) {
    }
}

static double now_in_seconds(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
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
            refuse_request(socket, "408 Request Timeout");
            return false;
        }
        if (input->length > MOST_HEAD) {
            refuse_request(socket, "431 Request Header Fields Too Large");
            return false;
        }
        if (!receive(socket, input)) {
            return false;
        }
        start = start == 0 ? now_in_seconds() : start;
    }
    if (!is_plain_head(input->letters, head)) {
        refuse_request(socket, "400 Bad Request");
        return false;
    }
    int64_t body = body_length(input->letters, head, MOST_BODY);
    size_t size;
    if (find_header(input->letters, head, "transfer-encoding:", &size) != NULL) {
        refuse_request(socket, "411 Length Required");
        return false;
    }
    if (body < 0) {
        refuse_request(socket, body == -1 ? "400 Bad Request" : "413 Content Too Large");
        return false;
    }
    size_t end = head + (size_t)body;
    if (input->length < end && header_has(input->letters, head, "expect:", "100-continue")) {
        const char *go_on = "HTTP/1.1 100 Continue\r\n\r\n";
        send_all(socket, go_on, strlen(go_on));
    }
    double limit = SECONDS_TO_WAIT + (double)body / SLOWEST_BODY;
    start = now_in_seconds();
    while (input->length < end) {
        if (now_in_seconds() - start > limit) {
            refuse_request(socket, "408 Request Timeout");
            return false;
        }
        if (!receive(socket, input)) {
            return false;
        }
    }
    if (!is_text(input->letters, (int64_t)end)) {
        refuse_request(socket, "400 Bad Request");
        return false;
    }
    connection->head = head;
    connection->body = (size_t)body;
    return true;
}

typedef struct {
    Server *server;
    Connection *connection;
} Visit;

/* Whether the visitor may ask for more after this. */
static bool wants_more(const char *head, size_t length) {
    static const char version[] = " HTTP/1.1\r\n";
    size_t size = sizeof version - 1;
    size_t end = (size_t)((const char *)memchr(head, '\n', length) - head) + 1;
    return end >= size && memcmp(head + end - size, version, size) == 0 &&
           !header_has(head, length, "connection:", "close");
}

static void *serve_connection(void *given) {
    Visit visit = *(Visit *)given;
    free(given);
    Server *server = visit.server;
    Connection *connection = visit.connection;
    Bytes *input = &connection->input;
    Bytes *output_bytes = &connection->output;
    bool stays = true;
    while (stays && read_request(connection)) {
        stays = wants_more(input->letters, connection->head);
        pthread_mutex_lock(&server->lock);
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
        pthread_mutex_unlock(&server->lock);
        const char *last = stays ? "\r\n" : "Connection: close\r\n\r\n";
        size_t head = connection->answer_head;
        stays = send_all(connection->socket, output_bytes->letters, head) &&
                send_all(connection->socket, last, strlen(last)) &&
                send_all(connection->socket, output_bytes->letters + head,
                         output_bytes->length - head) &&
                stays;
        output_bytes->length = 0;
        /* The next request may have started already. */
        size_t end = connection->head + connection->body;
        memmove(input->letters, input->letters + end, input->length - end);
        input->length -= end;
    }
    close(connection->socket);
    free(input->letters);
    free(output_bytes->letters);
    pthread_cond_destroy(&connection->wake);
    free(connection);
    pthread_mutex_lock(&server->lock);
    server->connections--;
    pthread_mutex_unlock(&server->lock);
    return NULL;
}

/* Gives a new visitor a thread, or sends them away if there are too many. */
static void welcome(Server *server, int socket) {
    prepare(socket);
    pthread_mutex_lock(&server->lock);
    bool has_room = server->connections < MOST_CONNECTIONS;
    server->connections += has_room;
    pthread_mutex_unlock(&server->lock);
    Connection *connection = has_room ? calloc(1, sizeof *connection) : NULL;
    Visit *visit = connection == NULL ? NULL : malloc(sizeof *visit);
    if (visit != NULL) {
        connection->socket = socket;
        pthread_cond_init(&connection->wake, NULL);
        *visit = (Visit){server, connection};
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
        pthread_cond_destroy(&connection->wake);
    }
    free(visit);
    free(connection);
    if (has_room) {
        pthread_mutex_lock(&server->lock);
        server->connections--;
        pthread_mutex_unlock(&server->lock);
    }
    const char *busy = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    send_all(socket, busy, strlen(busy));
    close(socket);
}

static void *accept_visitors(void *given) {
    Server *server = given;
    struct pollfd polled[MOST_ADDRESSES];
    for (int at = 0; at < server->count; at++) {
        polled[at] = (struct pollfd){.fd = server->sockets[at], .events = POLLIN};
    }
    for (;;) {
        if (poll(polled, (nfds_t)server->count, -1) < 0) {
            continue;
        }
        for (int at = 0; at < server->count; at++) {
            if (polled[at].revents == 0) {
                continue;
            }
            int socket = accept(server->sockets[at], NULL, NULL);
            if (socket >= 0) {
                welcome(server, socket);
            } else if (errno == EMFILE || errno == ENFILE || errno == ENOMEM) {
                /* Some others have to leave first. */
                struct timespec moment = {.tv_nsec = 50 * 1000 * 1000};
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
    Server *server = (Server *)resize(NULL, sizeof *server);
    *server = (Server){.count = 0};
    pthread_mutex_init(&server->lock, NULL);
    pthread_cond_init(&server->has_request, NULL);
    int error = 0;
    for (struct addrinfo *at = found; at != NULL && server->count < MOST_ADDRESSES;
         at = at->ai_next) {
        int new = socket(at->ai_family, SOCK_STREAM, 0);
        if (new < 0) {
            error = errno;
            continue;
        }
        int yes = 1;
        setsockopt(new, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
        if (at->ai_family == AF_INET6) {
            setsockopt(new, IPPROTO_IPV6, IPV6_V6ONLY, &yes, sizeof yes);
        }
        if (bind(new, at->ai_addr, at->ai_addrlen) != 0 || listen(new, 128) != 0) {
            /* Not every computer has every kind of address, but a port that
             * someone else uses is an error. */
            error = error == EADDRINUSE ? error : errno;
            close(new);
            continue;
        }
        server->sockets[server->count++] = new;
    }
    freeaddrinfo(found);
    pthread_t thread;
    if (server->count > 0 && error != EADDRINUSE) {
        error = pthread_create(&thread, NULL, accept_visitors, server);
        if (error == 0) {
            pthread_detach(thread);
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
    Text body;
} Incoming;

/* Waits for the next request. */
void flowt_net_next(Incoming *result, int64_t server_number) {
    Server *server = (Server *)(intptr_t)server_number;
    /* Whoever looks at the output should see what happened so far. */
    fflush(stdout);
    pthread_mutex_lock(&server->lock);
    while (server->first == NULL) {
        pthread_cond_wait(&server->has_request, &server->lock);
    }
    Connection *connection = server->first;
    server->first = connection->next;
    if (server->first == NULL) {
        server->last = NULL;
    }
    pthread_mutex_unlock(&server->lock);
    copy_letters(&result->head, connection->input.letters, (int64_t)connection->head);
    copy_letters(&result->body, connection->input.letters + connection->head,
                 (int64_t)connection->body);
    Visit *visit = (Visit *)resize(NULL, sizeof *visit);
    *visit = (Visit){server, connection};
    result->connection = (int64_t)(intptr_t)visit;
}

#ifdef FLOWT_GUARDED
/* The step of an answer, written in Flowt. It gets what the answers can change,
 * if there is something, and the function of the program. */
typedef void Step(void *result, const Incoming *incoming, const void *answer);
typedef void StepWith(void *result, const Incoming *incoming, void *state, const void *answer);

/* What a visitor asks for, such as "GET /animals", without letters that could
 * do something to the screen that it is shown on. */
static void describe(char *shown, size_t room, const Text *head) {
    size_t length = 0;
    int spaces = 0;
    for (int64_t at = 0; at < head->length; at++) {
        unsigned char letter = (unsigned char)head->letters[at];
        spaces += letter == ' ';
        if (letter == '\r' || letter == '\n' || spaces == 2) {
            break;
        }
        /* It ends before a letter that doesn't fit, and not in the middle. */
        if (length + 8 > room && (letter & 0xC0) != 0x80) {
            break;
        }
        bool is_control = letter < 0x20 || letter == 0x7F;
        if (letter == 0xC2 && at + 1 < head->length && (unsigned char)head->letters[at + 1] < 0xA0) {
            is_control = true;
            at++;
        }
        shown[length++] = is_control ? '?' : (char)letter;
    }
    shown[length] = '\0';
}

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
    describe(shown, sizeof shown, &incoming->head);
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
    case 429: return "Too Many Requests";
    case 500: return "Internal Server Error";
    case 503: return "Service Unavailable";
    default: return "Status";
    }
}

/* Hands the answer to the thread of the connection. Each line of `headers` is
 * one of them. */
static void reply(int64_t visit_number, int64_t status, const Text *headers, const char *body,
                  int64_t length) {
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
    const char *at = headers->letters;
    const char *end = at + headers->length;
    while (at < end) {
        const char *stop = memchr(at, '\n', (size_t)(end - at));
        stop = stop == NULL ? end : stop;
        for (; at < stop; at++) {
            /* A control character could start a header of its own. */
            if ((unsigned char)*at >= 0x20) {
                works = works && add_bytes(answer, at, 1);
            }
        }
        works = works && add_string(answer, "\r\n");
        at = stop + 1;
    }
    bool has_body = status != 204 && status != 304;
    if (has_body) {
        snprintf(line, sizeof line, "Content-Length: %lld\r\n", (long long)length);
        works = works && add_string(answer, line);
    }
    connection->answer_head = answer->length;
    bool only_head = connection->head >= 5 && memcmp(connection->input.letters, "HEAD ", 5) == 0;
    if (has_body && !only_head && length > 0) {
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
    reply(visit_number, status, headers, body->letters, body->length);
}

void flowt_net_reply_bytes(int64_t visit_number, int64_t status, const Text *headers,
                           const List *body) {
    reply(visit_number, status, headers, (const char *)body->items, body->count);
}

/* From now on the lines of this thread are shown right away. Its loop never
 * ends, so they would never have their turn. */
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
    const Text *body;
} Asked;

static void add_or_stop(bool works) {
    if (!works) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
}

static char *new_string(const char *letters, size_t length) {
    char *copy = resize(NULL, (int64_t)length + 1);
    memcpy(copy, letters, length);
    copy[length] = '\0';
    return copy;
}

static char *string_of(const Text *text) {
    return new_string(text->letters, (size_t)text->length);
}

static bool has_header(const Bytes *headers, const char *name) {
    size_t size;
    return find_header(headers->letters, headers->length, name, &size) != NULL;
}

/* Takes the headers of the program over, each on a line. The ones that say
 * where a message ends are for Flowt alone. */
static void take_headers(Bytes *into, const Text *headers) {
    const char *at = headers->letters;
    const char *end = at + headers->length;
    while (at < end) {
        const char *stop = memchr(at, '\n', (size_t)(end - at));
        stop = stop == NULL ? end : stop;
        size_t start = into->length;
        for (; at < stop; at++) {
            /* A control character could start a header of its own. */
            if ((unsigned char)*at >= 0x20) {
                add_or_stop(add_bytes(into, at, 1));
            }
        }
        add_or_stop(add_string(into, "\r\n"));
        const char *line = into->letters + start;
        size_t length = into->length - start;
        size_t size;
        if (find_header(line, length, "content-length:", &size) != NULL ||
            find_header(line, length, "transfer-encoding:", &size) != NULL ||
            find_header(line, length, "connection:", &size) != NULL) {
            into->length = start;
        }
        at = stop + 1;
    }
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

/* Takes out what is between the parts of a body that came in chunks. Returns
 * whether that worked. */
static bool join_chunks(Bytes *input, size_t head) {
    size_t from = head;
    size_t to = head;
    for (;;) {
        size_t size = 0;
        size_t start = from;
        for (; from < input->length; from++) {
            char letter = small_letter(input->letters[from]);
            bool is_digit = letter >= '0' && letter <= '9';
            if (!is_digit && !(letter >= 'a' && letter <= 'f')) {
                break;
            }
            size = size * 16 + (size_t)(is_digit ? letter - '0' : letter - 'a' + 10);
            if (size > MOST_ANSWER) {
                return false;
            }
        }
        const char *line = from == start ? NULL
                                         : memchr(input->letters + from, '\n', input->length - from);
        if (line == NULL) {
            return false;
        }
        from = (size_t)(line - input->letters) + 1;
        if (size == 0) {
            input->length = to;
            return true;
        }
        if (size + 2 > input->length - from) {
            return false;
        }
        memmove(input->letters + to, input->letters + from, size);
        to += size;
        from += size + 2;
    }
}

/* The status in the first line of an answer, or 0. */
static int status_in(const Bytes *input) {
    const char *space = memchr(input->letters, ' ', input->length);
    size_t at = space == NULL ? input->length : (size_t)(space - input->letters) + 1;
    int status = 0;
    for (; at < input->length && input->letters[at] >= '0' && input->letters[at] <= '9' &&
           status < 1000;
         at++) {
        status = status * 10 + (input->letters[at] - '0');
    }
    return status;
}

/* Reads a whole answer, and says how much of it is the head. */
static bool read_answer(int socket, const Asked *asked, Bytes *input, size_t *head,
                        Text *reason) {
    int64_t length = -1;
    bool in_chunks = false;
    for (;;) {
        if (*head == 0 && (*head = find_head(input)) > 0) {
            int status = status_in(input);
            if (status >= 100 && status < 200) {
                /* Only news about the answer, which comes after it. */
                memmove(input->letters, input->letters + *head, input->length - *head);
                input->length -= *head;
                *head = 0;
                continue;
            }
            size_t size;
            in_chunks = header_has(input->letters, *head, "transfer-encoding:", "chunked");
            if (strcmp(asked->method, "HEAD") == 0 || status == 204 || status == 304) {
                in_chunks = false;
                length = 0;
            } else if (!in_chunks &&
                       find_header(input->letters, *head, "content-length:", &size) != NULL) {
                length = body_length(input->letters, *head, MOST_ANSWER);
                if (length < 0) {
                    return refuse(reason, "What ", asked->site, " sends is too large.");
                }
            }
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
    if (in_chunks && !join_chunks(input, *head)) {
        return refuse(reason, "", asked->site, " stopped before its answer was complete.");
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
        {"host:", "Host: "}, {"user-agent:", "User-Agent: flowt"}, {"accept:", "Accept: */*"}};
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
    bool sends = asked->body->length > 0 || strcmp(asked->method, "POST") == 0 ||
                 strcmp(asked->method, "PUT") == 0 || strcmp(asked->method, "PATCH") == 0;
    if (sends) {
        char line[64];
        snprintf(line, sizeof line, "Content-Length: %lld\r\n", (long long)asked->body->length);
        works = works && add_string(&request, line);
    }
    works = works && add_string(&request, "Connection: close\r\n\r\n");
    if (asked->body->length > 0) {
        works = works && add_bytes(&request, asked->body->letters, (size_t)asked->body->length);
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
    CURL_EVERYTHING = 3,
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
        if (at == 0 || !has_header(&asked->headers, "content-type:")) {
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
    bool sends = asked->body->length > 0 || strcmp(asked->method, "POST") == 0 ||
                 strcmp(asked->method, "PUT") == 0 || strcmp(asked->method, "PATCH") == 0;
    if (strcmp(asked->method, "HEAD") == 0) {
        curl.set(request, CURL_WITHOUT_BODY, 1L);
    } else if (sends) {
        curl.set(request, CURL_BODY, asked->body->length == 0 ? "" : asked->body->letters);
        curl.set(request, CURL_BODY_LENGTH, (int64_t)asked->body->length);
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
                   const Text *headers, const Text *body) {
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
    Asked asked = {verb, whole, name, path, {0}, body};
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

/* Everything but plain letters, digits and four marks becomes "%C3" and so on. */
void flowt_net_encoded(Text *result, const Text *words) {
    flowt_text_start(result);
    for (int64_t at = 0; at < words->length; at++) {
        unsigned char letter = (unsigned char)words->letters[at];
        bool is_plain = (letter >= '0' && letter <= '9') || ((letter | 0x20) >= 'a' && (letter | 0x20) <= 'z') ||
                        (letter != 0 && strchr("-._~", letter) != NULL);
        char written[4];
        snprintf(written, sizeof written, is_plain ? "%c" : "%%%02X", letter);
        add_words(result, written);
    }
}

/* "%C3%A9" becomes a letter, and "+" a space. What isn't text then stays as it
 * was. */
void flowt_net_decoded(Text *result, const Text *word) {
    char *letters = resize(NULL, word->length + 1);
    int64_t length = 0;
    for (int64_t at = 0; at < word->length; at++) {
        char letter = word->letters[at];
        int value = 0;
        int digits = 0;
        while (letter == '%' && digits < 2 && at + 1 + digits < word->length) {
            char digit = small_letter(word->letters[at + 1 + digits]);
            if (digit >= '0' && digit <= '9') {
                value = value * 16 + digit - '0';
            } else if (digit >= 'a' && digit <= 'f') {
                value = value * 16 + digit - 'a' + 10;
            } else {
                break;
            }
            digits++;
        }
        if (digits == 2) {
            letters[length++] = (char)value;
            at += 2;
        } else {
            letters[length++] = letter == '+' ? ' ' : letter;
        }
    }
    if (is_text(letters, length)) {
        copy_letters(result, letters, length);
    } else {
        copy_letters(result, word->letters, word->length);
    }
    release(letters);
}
