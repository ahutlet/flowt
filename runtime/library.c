/* The parts of the library that need the system, or that would be slow in
 * Flowt. library/ has the Flowt side, which says what each function is for.
 *
 * This is built together with flowt.c, and only into programs that use it. The
 * places for a result come first, then the one for the reason of a failure,
 * and then the arguments. A function that can fail returns whether it did.
 */

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <sys/random.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif

typedef struct {
    bool there;
    Text value;
} MaybeText;

static void add_words(Text *text, const char *words) {
    flowt_text_add_letters(text, words, (int64_t)strlen(words));
}

static void copy_letters(Text *to, const char *letters, int64_t length) {
    flowt_text_start(to);
    flowt_text_add_letters(to, letters, length);
}

static void start_list(List *list) {
    *list = (List){NULL, 0, 0};
}

/* A list of bytes. */
static void list_of_bytes(List *list, const char *letters, int64_t length) {
    start_list(list);
    if (length > 0) {
        *list = (List){resize(NULL, length), length, length};
        memcpy(list->items, letters, (size_t)length);
    }
}

static void add_to_list(List *list, const char *letters, int64_t length) {
    if (list->count == list->room) {
        flowt_list_grow(list, sizeof(Text));
    }
    copy_letters((Text *)list->items + list->count, letters, length);
    list->count++;
}

/* Writes "<before><path><after>" as the reason, and frees nothing. */
static bool refuse(Text *reason, const char *before, const char *path, const char *after) {
    flowt_text_start(reason);
    add_words(reason, before);
    add_words(reason, path);
    add_words(reason, after);
    return true;
}

/* Text */

/* The bytes from one position up to another one. Both are where a letter starts. */
void flowt_text_cut(Text *result, const Text *word, int64_t start, int64_t end) {
    copy_letters(result, word->letters + start, end - start);
}

/* Whether some bytes are text is what library/letters.flowt says. */
bool flowt_is_text(const List *data);
void flowt_text_without_faults(const List *data, Text *result);

static bool is_text(const char *letters, int64_t length) {
    List data = {(void *)letters, length, 0};
    return flowt_is_text(&data);
}

void flowt_text_bytes(List *result, const Text *word) {
    list_of_bytes(result, word->letters, word->length);
}

bool flowt_text_from_bytes(Text *result, Text *reason, const List *data) {
    if (!is_text((const char *)data->items, data->count)) {
        return refuse(reason, "", "These bytes", " aren't text in UTF-8.");
    }
    copy_letters(result, (const char *)data->items, data->count);
    return false;
}

/* Text from outside, with a question mark in a diamond for every byte that
 * isn't text. */
static void copy_outside(Text *result, const char *letters, int64_t length) {
    if (is_text(letters, length)) {
        copy_letters(result, letters, length);
        return;
    }
    List data = {(void *)letters, length, 0};
    flowt_text_start(result);
    flowt_text_without_faults(&data, result);
}

void flowt_system_text(Text *result, const List *data) {
    copy_outside(result, data->items, data->count);
}

/* Files
 *
 * Each of these asks the system for one thing, and says how that went.
 * library/files.flowt decides what to do about it. They are in C because every system
 * writes its answers down in another way. An error is a number, and 0 is none. */

/* A path the way the system wants it. */
static int system_path(char *to, const Text *path) {
    if (path->length > PATH_MAX) {
        return ENAMETOOLONG;
    }
    if (memchr(path->letters, 0, (size_t)path->length) != NULL) {
        return EINVAL;
    }
    memcpy(to, path->letters, (size_t)path->length);
    to[path->length] = '\0';
    return 0;
}

/* In the order of Found in library/files.flowt. */
typedef struct {
    int64_t error;
    bool is_file;
    bool is_folder;
    int64_t size;
    int64_t rights;
    int64_t group;
    int64_t changed;
    bool is_ours;
    bool is_link;
} Found;

/* What is at a path. If that is a link, this is about the place that it leads to, or
 * about the link itself. */
void flowt_system_look(Found *result, const Text *path, bool follow) {
    char name[PATH_MAX + 1];
    struct stat about;
    *result = (Found){.error = system_path(name, path)};
    if (result->error == 0 && (follow ? stat(name, &about) : lstat(name, &about)) != 0) {
        result->error = errno;
    }
    if (result->error == 0) {
        result->is_file = S_ISREG(about.st_mode);
        result->is_folder = S_ISDIR(about.st_mode);
        result->size = (int64_t)about.st_size;
        result->rights = about.st_mode & 07777;
        result->group = (int64_t)about.st_gid;
        result->changed = (int64_t)about.st_mtime;
        /* Nobody else owns it, it has no second name, and this program may change it. */
        result->is_ours =
            about.st_uid == geteuid() && about.st_nlink == 1 && access(name, W_OK) == 0;
        result->is_link = S_ISLNK(about.st_mode);
    }
}

/* In the order of the constants in library/files.flowt. */
static const int ways_to_open[] = {
    O_RDONLY,
    O_WRONLY | O_CREAT | O_TRUNC,
    O_WRONLY | O_CREAT | O_APPEND,
    O_WRONLY | O_CREAT | O_EXCL,
};

/* The number of the open file, or an error below zero. */
int64_t flowt_system_open(const Text *path, int64_t way) {
    char name[PATH_MAX + 1];
    int error = system_path(name, path);
    if (error != 0) {
        return -error;
    }
    int file;
    do {
        file = open(name, ways_to_open[way] | O_CLOEXEC, 0666);
    } while (file < 0 && errno == EINTR);
    return file < 0 ? -errno : file;
}

int64_t flowt_system_same(int64_t file) {
    int same = fcntl((int)file, F_DUPFD_CLOEXEC, 0);
    return same < 0 ? -errno : same;
}

int64_t flowt_system_close(int64_t file) {
    /* It is closed after this even if a signal came. */
    return close((int)file) == 0 || errno == EINTR ? 0 : errno;
}

/* Adds up to this many bytes to a list. How many came, or an error below zero. */
int64_t flowt_system_read(List *data, int64_t file, int64_t most) {
    settle(data, 1);
    if (data->room - data->count < most) {
        int64_t room = data->count + most;
        room = room < data->room * 2 ? data->room * 2 : room;
        data->items = list_memory(data->items, room, 1);
        data->room = room;
    }
    ssize_t got;
    do {
        got = read((int)file, (char *)data->items + data->count, (size_t)most);
    } while (got < 0 && errno == EINTR);
    if (got < 0) {
        return -errno;
    }
    data->count += got;
    return got;
}

static int64_t write_all(int64_t file, const char *letters, int64_t length) {
    while (length > 0) {
        /* Some systems take no more than this at once. */
        ssize_t gone = write((int)file, letters, (size_t)(length < 1 << 30 ? length : 1 << 30));
        if (gone < 0 && errno != EINTR) {
            return errno;
        }
        gone = gone < 0 ? 0 : gone;
        letters += gone;
        length -= gone;
    }
    return 0;
}

int64_t flowt_system_write(const Text *page, int64_t file) {
    return write_all(file, page->letters, page->length);
}

int64_t flowt_system_write_bytes(const List *data, int64_t file) {
    return write_all(file, data->items, data->count);
}

/* Lets the same people use an open file as another one. */
int64_t flowt_system_allow(int64_t file, int64_t rights, int64_t group) {
    bool works = fchmod((int)file, (mode_t)rights) == 0 &&
                 (group < 0 || fchown((int)file, (uid_t)-1, (gid_t)group) == 0);
    return works ? 0 : errno;
}

int64_t flowt_system_rename(const Text *old, const Text *new) {
    char from[PATH_MAX + 1];
    char to[PATH_MAX + 1];
    int error = system_path(from, old);
    error = error != 0 ? error : system_path(to, new);
    return error != 0 ? error : rename(from, to) == 0 ? 0 : errno;
}

int64_t flowt_system_delete(const Text *path) {
    char name[PATH_MAX + 1];
    int error = system_path(name, path);
    return error != 0 ? error : unlink(name) == 0 ? 0 : errno;
}

int64_t flowt_system_make_folder(const Text *path) {
    char name[PATH_MAX + 1];
    int error = system_path(name, path);
    return error != 0 ? error : mkdir(name, 0777) == 0 ? 0 : errno;
}

int64_t flowt_system_delete_folder(const Text *path) {
    char name[PATH_MAX + 1];
    int error = system_path(name, path);
    return error != 0 ? error : rmdir(name) == 0 ? 0 : errno;
}

int64_t flowt_system_go_to(int64_t place, int64_t file) {
    return lseek((int)file, (off_t)place, SEEK_SET) < 0 ? errno : 0;
}

/* A new folder that only this user can look into. */
void flowt_system_temporary_folder(MaybeText *result) {
    const char *place = getenv("TMPDIR");
    char name[PATH_MAX + 1];
    int length = snprintf(name, sizeof name, "%s/flowt-XXXXXX",
                          place == NULL || *place == '\0' ? "/tmp" : place);
    result->there = length > 0 && length < (int)sizeof name && is_text(name, length) &&
                    mkdtemp(name) != NULL;
    if (result->there) {
        copy_letters(&result->value, name, length);
    }
}

/* The place that a path leads to, through every link. */
void flowt_system_real_path(MaybeText *result, const Text *path) {
    char name[PATH_MAX + 1];
    char *real = system_path(name, path) == 0 ? realpath(name, NULL) : NULL;
    result->there = real != NULL && is_text(real, (int64_t)strlen(real));
    if (result->there) {
        copy_letters(&result->value, real, (int64_t)strlen(real));
    }
    free(real);
}

/* As in library/files.flowt. */
enum { ONLY_FILES, ONLY_FOLDERS, EVERY_NAME };

/* Adds the names of the files in a folder, of the folders, or all of them, and counts those
 * that aren't text. */
int64_t flowt_system_names(const Text *path, int64_t kind, List *names, int64_t *odd) {
    char name[PATH_MAX + 1];
    int64_t error = system_path(name, path);
    DIR *folder = error == 0 ? opendir(name) : NULL;
    if (folder == NULL) {
        return error != 0 ? error : errno;
    }
    struct dirent *entry;
    while ((errno = 0, entry = readdir(folder)) != NULL) {
        /* A link that leads nowhere counts as a file. */
        struct stat about = {.st_mode = S_IFREG};
        if (kind != EVERY_NAME && fstatat(dirfd(folder), entry->d_name, &about, 0) != 0) {
            about.st_mode = S_IFREG;
        }
        /* Reading a pipe or a device could wait for ever, so those are no files. */
        if ((kind == ONLY_FOLDERS && !S_ISDIR(about.st_mode)) ||
            (kind == ONLY_FILES && !S_ISREG(about.st_mode))) {
            continue;
        }
        int64_t length = (int64_t)strlen(entry->d_name);
        if (is_text(entry->d_name, length)) {
            add_to_list(names, entry->d_name, length);
        } else {
            ++*odd;
        }
    }
    error = errno;
    closedir(folder);
    return error;
}

/* What the system says about an error. */
void flowt_system_words(Text *result, int64_t error) {
    flowt_text_start(result);
    add_words(result, strerror((int)error));
}

/* Input */

static bool read_line(MaybeText *result) {
    char *letters = NULL;
    int64_t length = 0;
    int64_t room = 0;
    int letter;
    while ((letter = getc(stdin)) != EOF && letter != '\n') {
        if (length == room) {
            room = room == 0 ? 80 : room * 2;
            letters = resize(letters, room);
        }
        letters[length++] = (char)letter;
    }
    result->there = letter != EOF || length > 0;
    if (result->there) {
        if (length > 0 && letters[length - 1] == '\r') {
            length--;
        }
        copy_outside(&result->value, letters == NULL ? "" : letters, length);
    }
    release(letters);
    return result->there;
}

/* Whether a whole line is here already. It only knows that where the system
 * shows what it has read. */
static bool has_line(void) {
#if defined(__GLIBC__)
    size_t length = (size_t)(stdin->_IO_read_end - stdin->_IO_read_ptr);
    return length > 0 && memchr(stdin->_IO_read_ptr, '\n', length) != NULL;
#elif defined(__APPLE__)
    return stdin->_r > 0 && memchr(stdin->_p, '\n', (size_t)stdin->_r) != NULL;
#else
    return false;
#endif
}

void flowt_next_line(MaybeText *result) {
    /* Whoever sends the lines, a person or a program, may be waiting for what
     * was printed. So that goes out before this waits. */
    if (!has_line()) {
        struct pollfd input = {.fd = fileno(stdin), .events = POLLIN};
        if (poll(&input, 1, 0) == 0) {
            fflush(stdout);
        }
    }
    read_line(result);
}

void flowt_answer(MaybeText *result, const Text *question) {
    write_out(question->letters, question->length);
    fflush(stdout);
    read_line(result);
}

void flowt_arguments(List *result) {
    start_list(result);
    for (int at = 1; at < flowt_argument_count; at++) {
        const char *word = flowt_arguments_given[at];
        add_to_list(result, "", 0);
        copy_outside((Text *)result->items + result->count - 1, word, (int64_t)strlen(word));
    }
}

/* For what went wrong, and not for what the program gives to others. */
void flowt_show_problem(const Text *line) {
    fflush(stdout);
    flockfile(stderr);
    fwrite(line->letters, 1, (size_t)line->length, stderr);
    fputc('\n', stderr);
    funlockfile(stderr);
}

/* As in compiler/testing.flowt. */
enum { ENDED_IN_TEST = 250 };

/* Ends the program here. Others see the status: 0 says that all went well. */
void flowt_end_program(int64_t status) {
    if (fflush(stdout) != 0) {
        flowt_stop(flowt_output_message, flowt_output_message_length);
    }
    int said = status >= 0 && status <= 255 ? (int)status : 1;
    /* A test that ends the program hasn't come to its last line. */
    exit(said == 0 && getenv("FLOWT_TEST_NUMBER") != NULL ? ENDED_IN_TEST : said);
}

/* Whether "flowt test" started this program for the test with this number. It
 * starts the program once for each. */
bool flowt_is_test(int64_t number) {
    const char *said = getenv("FLOWT_TEST_NUMBER");
    return said != NULL && strtoll(said, NULL, 10) == number;
}

/* A value from the environment of the program. */
void flowt_setting(MaybeText *result, const Text *name) {
    result->there = false;
    if (name->length == 0 || memchr(name->letters, 0, (size_t)name->length) != NULL ||
        memchr(name->letters, '=', (size_t)name->length) != NULL) {
        return;
    }
    char *wanted = resize(NULL, name->length + 1);
    memcpy(wanted, name->letters, (size_t)name->length);
    wanted[name->length] = '\0';
    const char *found = getenv(wanted);
    release(wanted);
    if (found != NULL) {
        result->there = true;
        copy_outside(&result->value, found, (int64_t)strlen(found));
    }
}

/* The folder of the file that the program is in. "flowt run" says which one it
 * is, because the program itself is in a temporary folder then. */
void flowt_program_folder(Text *result) {
#ifndef FLOWT_LIBRARY
    if (flowt_folder_of_code != NULL) {
        copy_outside(result, flowt_folder_of_code, (int64_t)strlen(flowt_folder_of_code));
        return;
    }
#endif
    char path[PATH_MAX + 1] = "";
#if defined(__APPLE__)
    char found[PATH_MAX + 1];
    uint32_t size = sizeof found;
    if (_NSGetExecutablePath(found, &size) != 0 || realpath(found, path) == NULL) {
        path[0] = '\0';
    }
#elif defined(__linux__)
    ssize_t length = readlink("/proc/self/exe", path, PATH_MAX);
    path[length < 0 ? 0 : length] = '\0';
#endif
    char *slash = strrchr(path, '/');
    if (slash == NULL) {
        copy_letters(result, ".", 1);
    } else {
        copy_outside(result, path, slash == path ? 1 : slash - path);
    }
}

/* Time */

enum { ONE_DAY = 24 * 60 * 60, KNOWN_DAYS = 512 };

/* How far the clock here was ahead of the one in Greenwich, in seconds. */
static int64_t find_offset(int64_t seconds) {
    time_t at = (time_t)seconds;
    struct tm parts = {0};
    return localtime_r(&at, &parts) == NULL ? 0 : (int64_t)parts.tm_gmtoff;
}

/* The same, but the system isn't asked again for a day whose clocks didn't change.
 * It lets only one thread ask at a time, so a parallel loop would wait for that. */
int64_t flowt_clock_ahead(int64_t seconds) {
    typedef struct {
        int64_t day; /* one more than its number, so that 0 is none */
        int64_t offset;
        bool changes;
    } Known;
    static EACH_THREAD Known known[KNOWN_DAYS];
    int64_t day = seconds / ONE_DAY - (seconds % ONE_DAY < 0);
    Known *found = &known[(uint64_t)day % KNOWN_DAYS];
    if (found->day != day + 1 || day == -1) {
        int64_t start = find_offset(day * ONE_DAY);
        bool changes = start != find_offset(day * ONE_DAY + ONE_DAY - 1);
        *found = (Known){day + 1, start, changes};
    }
    return found->changes ? find_offset(seconds) : found->offset;
}

int64_t flowt_seconds_since_1970(void) {
    return (int64_t)time(NULL);
}

static double steady_seconds(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
}

void flowt_pause(double seconds) {
    /* The program shows what it has done so far. */
    fflush(stdout);
    if (!(seconds > 0)) {
        return;
    }
    seconds = seconds < 1e9 ? seconds : 1e9;
    struct timespec left = {.tv_sec = (time_t)seconds};
    left.tv_nsec = (long)((seconds - (double)left.tv_sec) * 1e9);
    while (nanosleep(&left, &left) != 0 && errno == EINTR) {
    }
}

static double started;

__attribute__((constructor)) static void start_clock(void) {
    started = steady_seconds();
}

double flowt_seconds_running(void) {
    return steady_seconds() - started;
}

/* Other programs
 *
 * library/programs.flowt says what comes out of this. */

extern char **environ;
#ifndef __APPLE__
int pipe2(int ends[2], int ways);
#endif

/* Two ends of a pipe that other programs don't get by accident. */
static bool new_pipe(int ends[2]) {
#ifdef __APPLE__
    if (pipe(ends) != 0) {
        return false;
    }
    fcntl(ends[0], F_SETFD, FD_CLOEXEC);
    fcntl(ends[1], F_SETFD, FD_CLOEXEC);
#else
    if (pipe2(ends, O_CLOEXEC) != 0) {
        return false;
    }
#endif
    fcntl(ends[0], F_SETFL, O_NONBLOCK);
    return true;
}

/* A file with this in it that has no name, so it goes when it is closed. */
static int nameless_file(const Text *page) {
    FILE *file = tmpfile();
    if (file == NULL) {
        return -1;
    }
    int number = fcntl(fileno(file), F_DUPFD_CLOEXEC, 3);
    fclose(file);
    if (number >= 0 && (write_all(number, page->letters, page->length) != 0 ||
                        lseek(number, 0, SEEK_SET) != 0)) {
        close(number);
        return -1;
    }
    return number;
}

/* Takes what is there now. Returns whether more can come. */
static bool take_output(int from, List *data) {
    /* A program that never stops talking still has to end in time. */
    for (int turn = 0; turn < 64; turn++) {
        int64_t got = flowt_system_read(data, from, 65536);
        if (got == -EAGAIN || got == -EWOULDBLOCK) {
            return true;
        }
        if (got <= 0) {
            return false;
        }
    }
    return true;
}

/* Starts a program with these words after its name, and waits until it ends. Its status is
 * 128 and the signal if one ended it. Returns 0, an error, or -1 if it took longer than so
 * many seconds, which is no limit below zero. */
int64_t flowt_system_program(const Text *name, const List *words, const Text *input,
                             const Text *folder, double seconds, List *said, List *complained,
                             int64_t *status) {
    char place[PATH_MAX + 1];
    int error = folder->length > 0 ? system_path(place, folder) : 0;
    if (error != 0) {
        return error;
    }
    const Text *all = words->items;
    char **strings = (char **)resize(NULL, (words->count + 2) * (int64_t)sizeof *strings);
    int64_t count = 0;
    for (int64_t at = -1; at < words->count; at++) {
        const Text *word = at < 0 ? name : &all[at];
        /* C ends a word at a zero, so what comes after it would be lost. */
        if (memchr(word->letters, 0, (size_t)word->length) != NULL) {
            error = EINVAL;
            break;
        }
        char *string = resize(NULL, word->length + 1);
        memcpy(string, word->letters, (size_t)word->length);
        string[word->length] = '\0';
        strings[count++] = string;
    }
    strings[count] = NULL;
    int from_output[2] = {-1, -1};
    int from_errors[2] = {-1, -1};
    int to_input = -1;
    pid_t program = 0;
    if (error == 0) {
        to_input = input->length > 0 ? nameless_file(input) : open("/dev/null", O_RDONLY | O_CLOEXEC);
        bool is_ready = to_input >= 0 && new_pipe(from_output) && new_pipe(from_errors);
        error = is_ready ? 0 : errno;
    }
    if (error == 0) {
        posix_spawn_file_actions_t steps;
        posix_spawn_file_actions_init(&steps);
        posix_spawn_file_actions_adddup2(&steps, to_input, 0);
        posix_spawn_file_actions_adddup2(&steps, from_output[1], 1);
        posix_spawn_file_actions_adddup2(&steps, from_errors[1], 2);
        if (folder->length > 0) {
            /* Macs have one without "_np" since 2025, and the older ones only have this. */
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            error = posix_spawn_file_actions_addchdir_np(&steps, place);
#pragma clang diagnostic pop
        }
        posix_spawnattr_t settings;
        posix_spawnattr_init(&settings);
        /* What this program doesn't listen to is only its own business. */
        sigset_t usual;
        sigemptyset(&usual);
        sigaddset(&usual, SIGXFSZ);
        posix_spawnattr_setsigdefault(&settings, &usual);
        posix_spawnattr_setflags(&settings, POSIX_SPAWN_SETSIGDEF);
#ifdef __APPLE__
        posix_spawnattr_setflags(&settings, POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETSIGDEF);
#endif
        if (error == 0) {
            error = posix_spawnp(&program, strings[0], &steps, &settings, strings, environ);
        }
        posix_spawnattr_destroy(&settings);
        posix_spawn_file_actions_destroy(&steps);
    }
    for (int64_t at = 0; at < count; at++) {
        release(strings[at]);
    }
    release((void *)strings);
    for (int at = 0; at < 3; at++) {
        int done = at == 0 ? to_input : at == 1 ? from_output[1] : from_errors[1];
        if (done >= 0) {
            close(done);
        }
    }
    struct pollfd both[2] = {{from_output[0], POLLIN, 0}, {from_errors[0], POLLIN, 0}};
    List *into[2] = {said, complained};
    double start = steady_seconds();
    int ended = 0;
    bool has_ended = error != 0;
    bool took_too_long = false;
    while (!has_ended) {
        /* What it started itself can keep the pipes open after its own end, so that is
         * looked at too, and not only whether something comes. */
        pid_t found = waitpid(program, &ended, both[0].fd < 0 && both[1].fd < 0 && seconds < 0 ? 0 : WNOHANG);
        has_ended = found == program || (found < 0 && errno != EINTR);
        if (!has_ended && seconds >= 0 && steady_seconds() - start > seconds) {
            took_too_long = true;
            kill(program, SIGKILL);
            while (waitpid(program, &ended, 0) < 0 && errno == EINTR) {
            }
            has_ended = true;
        }
        if (!has_ended) {
            /* Short at first, because most programs are quick. */
            double passed = steady_seconds() - start;
            poll(both, 2, passed < 0.05 ? 1 : 20);
        }
        for (int at = 0; at < 2; at++) {
            if (both[at].fd >= 0 && !take_output(both[at].fd, into[at])) {
                close(both[at].fd);
                both[at].fd = -1;
            }
        }
    }
    for (int at = 0; at < 2; at++) {
        if (both[at].fd >= 0) {
            close(both[at].fd);
        }
    }
    *status = WIFSIGNALED(ended) ? 128 + WTERMSIG(ended) : WEXITSTATUS(ended);
    return error != 0 ? error : took_too_long ? -1 : 0;
}

/* Random numbers
 *
 * This is xoshiro256** by David Blackman and Sebastiano Vigna, started from
 * one number with their splitmix64. */

static EACH_THREAD uint64_t random_state[4];
static EACH_THREAD bool random_started;

static void start_random(uint64_t number) {
    for (int at = 0; at < 4; at++) {
        number += 0x9E3779B97F4A7C15;
        uint64_t mixed = number;
        mixed = (mixed ^ (mixed >> 30)) * 0xBF58476D1CE4E5B9;
        mixed = (mixed ^ (mixed >> 27)) * 0x94D049BB133111EB;
        random_state[at] = mixed ^ (mixed >> 31);
    }
    random_started = true;
}

static uint64_t turned(uint64_t bits, int by) {
    return bits << by | bits >> (64 - by);
}

uint64_t flowt_random_bits(void) {
    if (!random_started) {
        uint64_t number;
        if (getentropy(&number, sizeof number) != 0) {
            struct timespec now;
            clock_gettime(CLOCK_REALTIME, &now);
            number = (uint64_t)now.tv_sec * 1000000007 + (uint64_t)now.tv_nsec + (uint64_t)getpid();
        }
        start_random(number);
    }
    uint64_t *state = random_state;
    uint64_t result = turned(state[1] * 5, 7) * 9;
    uint64_t next = state[1] << 17;
    state[2] ^= state[0];
    state[3] ^= state[1];
    state[1] ^= state[2];
    state[0] ^= state[3];
    state[2] ^= next;
    state[3] = turned(state[3], 45);
    return result;
}

/* Bytes that nobody can guess. The system gives them, or an error. */
int64_t flowt_system_secrets(List *data, int64_t size) {
    settle(data, 1);
    unsigned char part[256];
    for (int64_t left = size; left > 0;) {
        size_t next = left < (int64_t)sizeof part ? (size_t)left : sizeof part;
        if (getentropy(part, next) != 0) {
            return errno;
        }
        for (size_t at = 0; at < next; at++) {
            if (data->count == data->room) {
                flowt_list_grow(data, 1);
            }
            ((unsigned char *)data->items)[data->count++] = part[at];
        }
        left -= (int64_t)next;
    }
    return 0;
}

void flowt_random_seed(int64_t number) {
    start_random((uint64_t)number);
}

/* Memory */

/* A Memory in library/memory.flowt. */
typedef struct {
    bool there;
    void *start;
} Room;

void flowt_memory_resize(Room *room, int64_t places, int64_t size, const void *unused) {
    (void)unused;
    void *old = room->there ? room->start : NULL;
    if (places > 0) {
        room->start = list_memory(old, places, size);
        room->there = true;
    } else {
        release(old);
        room->there = false;
    }
}

/* The items of a list, as a Memory. */
void flowt_memory_of_list(Room *result, const List *list, int64_t size, const void *unused) {
    (void)size;
    (void)unused;
    *result = (Room){list->count > 0, list->items};
}

/* Shared values, for library/shared.flowt */

#if defined(FLOWT_PARALLEL) || defined(FLOWT_GIVES_FUNCTIONS)
#include <pthread.h>
static pthread_mutex_t shared_lock = PTHREAD_MUTEX_INITIALIZER;
#endif
/* How many times this thread is in here. It has the lock from the first one on. */
static EACH_THREAD int shared_depth;
static int64_t shared_turn;

#ifdef FLOWT_GUARDED
/* What the answer had taken from the memory before each of them. What is made in here belongs
 * to the shared value and not to the answer, so it stays if that stops later. */
enum { MOST_SHARED_DEPTH = 64 };
static _Thread_local Pieces taken_before[MOST_SHARED_DEPTH];
#endif

int64_t flowt_shared_enter(void) {
#ifdef FLOWT_GUARDED
    if (shared_depth == MOST_SHARED_DEPTH) {
        static const char message[] = "Too many shared values are changed inside of each other.\n";
        flowt_stop(message, (int64_t)sizeof message - 1);
    }
#endif
#if defined(FLOWT_PARALLEL) || defined(FLOWT_GIVES_FUNCTIONS)
    if (shared_depth == 0) {
        pthread_mutex_lock(&shared_lock);
    }
#endif
#ifdef FLOWT_GUARDED
    taken_before[shared_depth] = taken;
    taken = (Pieces){0};
#endif
    if (shared_depth++ == 0) {
        shared_turn++;
    }
    return shared_turn;
}

static void leave_shared(bool kept) {
    shared_depth--;
#ifdef FLOWT_GUARDED
    clear(&taken, kept);
    taken = taken_before[shared_depth];
#else
    (void)kept;
#endif
#if defined(FLOWT_PARALLEL) || defined(FLOWT_GIVES_FUNCTIONS)
    if (shared_depth == 0) {
        pthread_mutex_unlock(&shared_lock);
    }
#endif
}

void flowt_shared_leave(void) {
    leave_shared(true);
}

#ifdef FLOWT_GUARDED
/* After an answer that stopped in there. */
static void leave_all_shared(void) {
    while (shared_depth > 0) {
        leave_shared(false);
    }
}
#endif

bool flowt_shared_is_answering(void) {
#ifdef FLOWT_GUARDED
    return way_out != NULL;
#else
    return false;
#endif
}

void flowt_shared_refuse(void) {
    static const char message[] = "A function that changes something shared can't change the same "
                                  "thing again while it does.\n";
    flowt_stop(message, (int64_t)sizeof message - 1);
}
