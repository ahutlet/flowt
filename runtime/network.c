/* The network, for library/network.flowt: HTTP/1.1 on plain sockets.
 *
 * A server has a thread for each connection, which reads whole requests and
 * sends the answers. In between a request waits in a queue until the program
 * takes it. So a slow visitor never holds up the others, and the program never
 * shares anything with these threads but the queue. */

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

/* The length that a message says its body has: 0 without one, and -1 if it
 * can't be read or is over the limit. */
static int64_t body_length(const char *head, size_t length, int64_t most) {
    size_t size;
    const char *value = find_header(head, length, "content-length:", &size);
    if (value == NULL) {
        return 0;
    }
    int64_t number = 0;
    for (size_t at = 0; at < size; at++) {
        if (value[at] < '0' || value[at] > '9' || number > most) {
            return -1;
        }
        number = number * 10 + (value[at] - '0');
    }
    return size == 0 || number > most ? -1 : number;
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

/* Reads one whole request. Refuses what this server can't deal with. */
static bool read_request(Connection *connection) {
    Bytes *input = &connection->input;
    int socket = connection->socket;
    size_t head;
    while ((head = find_head(input)) == 0) {
        if (input->length > MOST_HEAD) {
            refuse_request(socket, "431 Request Header Fields Too Large");
            return false;
        }
        if (!receive(socket, input)) {
            return false;
        }
    }
    int64_t body = body_length(input->letters, head, MOST_BODY);
    size_t size;
    if (find_header(input->letters, head, "transfer-encoding:", &size) != NULL) {
        refuse_request(socket, "411 Length Required");
        return false;
    }
    if (body < 0) {
        refuse_request(socket, "413 Content Too Large");
        return false;
    }
    size_t end = head + (size_t)body;
    if (input->length < end && header_has(input->letters, head, "expect:", "100-continue")) {
        const char *go_on = "HTTP/1.1 100 Continue\r\n\r\n";
        send_all(socket, go_on, strlen(go_on));
    }
    while (input->length < end) {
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
        return false;
    }
    way_out = NULL;
    clear(&taken, false);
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
void flowt_net_reply(int64_t visit_number, int64_t status, const Text *headers, const Text *body) {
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
        snprintf(line, sizeof line, "Content-Length: %lld\r\n", (long long)body->length);
        works = works && add_string(answer, line);
    }
    connection->answer_head = answer->length;
    bool only_head = connection->head >= 5 && memcmp(connection->input.letters, "HEAD ", 5) == 0;
    if (has_body && !only_head) {
        works = works && add_bytes(answer, body->letters, (size_t)body->length);
    }
    if (!works) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    pthread_mutex_lock(&server->lock);
    connection->answered = true;
    pthread_cond_signal(&connection->wake);
    pthread_mutex_unlock(&server->lock);
}

/* From now on the lines of this thread are shown right away. Its loop never
 * ends, so they would never have their turn. */
void flowt_net_show_lines(void) {
#ifdef FLOWT_PARALLEL
    shows_lines = true;
#endif
}

/* Asking */

typedef struct {
    Text head;
    Text body;
} Answer;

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

/* Asks for one page, and reads the whole answer. */
bool flowt_net_exchange(Answer *result, Text *reason, const Text *host, const Text *path) {
    for (const Text *text = host; text != NULL; text = text == host ? path : NULL) {
        for (int64_t at = 0; at < text->length; at++) {
            if ((unsigned char)text->letters[at] <= 0x20) {
                return refuse(reason, "", "An address", " can't have spaces in it. Write %20 instead.");
            }
        }
    }
    char *name = resize(NULL, host->length + 1);
    memcpy(name, host->letters, (size_t)host->length);
    name[host->length] = '\0';
    struct addrinfo *found = look_up(host, "80", false, reason);
    if (found == NULL) {
        release(name);
        return true;
    }
    int socket = connect_to(found);
    freeaddrinfo(found);
    Bytes output_bytes = {0};
    Bytes input = {0};
    bool failed = true;
    if (socket < 0) {
        refuse(reason, "", name, " doesn't answer.");
        goto done;
    }
    if (!add_string(&output_bytes, "GET ") ||
        !add_bytes(&output_bytes, path->letters, (size_t)path->length) ||
        !add_string(&output_bytes, " HTTP/1.1\r\nHost: ") || !add_string(&output_bytes, name) ||
        !add_string(&output_bytes, "\r\nUser-Agent: flowt\r\nAccept: */*\r\nConnection: close\r\n\r\n")) {
        flowt_stop(flowt_memory_message, flowt_memory_message_length);
    }
    if (!send_all(socket, output_bytes.letters, output_bytes.length)) {
        refuse(reason, "", name, " ended the connection.");
        goto done;
    }
    size_t head = 0;
    int64_t length = -1;
    bool in_chunks = false;
    for (;;) {
        if (head > 0 && length >= 0 && input.length >= head + (size_t)length) {
            break;
        }
        if (input.length > MOST_ANSWER) {
            refuse(reason, "What ", name, " sends is too large.");
            goto done;
        }
        errno = 0;
        if (!receive(socket, &input)) {
            if (head > 0 && length < 0 && errno == 0) {
                break;
            }
            refuse(reason, "", name, " stopped before its answer was complete.");
            goto done;
        }
        if (head == 0 && (head = find_head(&input)) > 0) {
            size_t size;
            in_chunks = header_has(input.letters, head, "transfer-encoding:", "chunked");
            if (!in_chunks && find_header(input.letters, head, "content-length:", &size) != NULL) {
                length = body_length(input.letters, head, MOST_ANSWER);
                if (length < 0) {
                    refuse(reason, "What ", name, " sends is too large.");
                    goto done;
                }
            }
        }
    }
    if (length >= 0) {
        input.length = head + (size_t)length;
    }
    if (in_chunks && !join_chunks(&input, head)) {
        refuse(reason, "", name, " stopped before its answer was complete.");
        goto done;
    }
    if (!is_text(input.letters, (int64_t)input.length)) {
        refuse(reason, "What ", name, " sent isn't text.");
        goto done;
    }
    copy_letters(&result->head, input.letters, (int64_t)head);
    copy_letters(&result->body, input.letters + head, (int64_t)(input.length - head));
    failed = false;
done:
    if (socket >= 0) {
        close(socket);
    }
    free(output_bytes.letters);
    free(input.letters);
    release(name);
    return failed;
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
