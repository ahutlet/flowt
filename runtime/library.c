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
#include <sys/random.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif

typedef struct {
    bool there;
    int64_t value;
} MaybeInt;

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

/* Reading numbers */

static bool is_digit(char letter) {
    return letter >= '0' && letter <= '9';
}

/* Where the digits that start at `at` end. */
static int64_t skip_digits(const Text *line, int64_t at) {
    while (at < line->length && is_digit(line->letters[at])) {
        at++;
    }
    return at;
}

static bool refuse_number(Text *reason, const Text *line, const char *why) {
    flowt_text_start(reason);
    flowt_text_show(reason, line);
    add_words(reason, why);
    return true;
}

/* `lowest` is how far below zero it goes, without the minus sign. */
static bool read_whole(int64_t *result, Text *reason, const Text *line, const char *name,
                       uint64_t lowest, uint64_t highest) {
    bool negative = line->length > 0 && line->letters[0] == '-';
    if (line->length == negative || skip_digits(line, negative) != line->length) {
        return refuse_number(reason, line, " isn't a whole number.");
    }
    uint64_t size = 0;
    bool fits = true;
    for (int64_t at = negative; at < line->length && fits; at++) {
        uint64_t digit = (uint64_t)(line->letters[at] - '0');
        fits = size <= (UINT64_MAX - digit) / 10;
        size = size * 10 + digit;
    }
    if (!fits || size > (negative ? lowest : highest)) {
        refuse_number(reason, line, " doesn't fit in ");
        add_words(reason, name);
        add_words(reason, name[1] == 'n' ? ". An" : ". A");
        add_words(reason, strchr(name, ' '));
        add_words(reason, " goes from ");
        add_words(reason, lowest == 0 ? "" : "-");
        flowt_text_add_whole(reason, (int64_t)lowest, false);
        add_words(reason, " to ");
        flowt_text_add_whole(reason, (int64_t)highest, false);
        add_words(reason, ".");
        return true;
    }
    *result = (int64_t)(negative ? 0 - size : size);
    return false;
}

#define READ_WHOLE(function, type, name, lowest, highest)              \
    bool function(type *result, Text *reason, const Text *line) {      \
        int64_t value;                                                 \
        if (read_whole(&value, reason, line, name, lowest, highest)) { \
            return true;                                               \
        }                                                              \
        *result = (type)value;                                         \
        return false;                                                  \
    }

READ_WHOLE(flowt_read_int, int64_t, "an Int", (uint64_t)1 << 63, INT64_MAX)
READ_WHOLE(flowt_read_int8, int8_t, "an Int8", 128, INT8_MAX)
READ_WHOLE(flowt_read_int16, int16_t, "an Int16", 32768, INT16_MAX)
READ_WHOLE(flowt_read_int32, int32_t, "an Int32", 2147483648, INT32_MAX)
READ_WHOLE(flowt_read_uint8, uint8_t, "a UInt8", 0, UINT8_MAX)
READ_WHOLE(flowt_read_uint16, uint16_t, "a UInt16", 0, UINT16_MAX)
READ_WHOLE(flowt_read_uint32, uint32_t, "a UInt32", 0, UINT32_MAX)
READ_WHOLE(flowt_read_uint64, uint64_t, "a UInt64", 0, UINT64_MAX)

/* Checks the form first, because strtod reads much more than Flowt writes. */
static bool read_decimal(double *result, Text *reason, const Text *line, bool small) {
    const char *letters = line->letters;
    int64_t length = line->length;
    int64_t start = length > 0 && letters[0] == '-';
    int64_t at = skip_digits(line, start);
    bool has_whole = at > start;
    bool has_places = true;
    if (at < length && letters[at] == '.') {
        int64_t places = at + 1;
        at = skip_digits(line, places);
        has_places = at > places;
    }
    bool has_digits = has_whole && has_places;
    bool is_close = at == length && (has_whole || (has_places && at > start + 1));
    if (has_digits && at < length && (letters[at] == 'e' || letters[at] == 'E')) {
        int64_t power = at + 1;
        power += power < length && (letters[power] == '-' || letters[power] == '+');
        at = skip_digits(line, power);
        has_digits = at > power;
    }
    if (!has_digits || at != length) {
        return refuse_number(reason, line,
                             !is_close    ? " isn't a number."
                             : !has_whole ? " isn't a number. It needs a digit before the point."
                                          : " isn't a number. It needs a digit after the point.");
    }
    Text copy;
    copy_letters(&copy, letters, length);
    flowt_text_add_letters(&copy, "", 1);
    *result = small ? (double)strtof(copy.letters, NULL) : strtod(copy.letters, NULL);
    flowt_text_free(&copy);
    if (__builtin_isinf(*result)) {
        return refuse_number(reason, line,
                             small ? " is too large for a Float32." : " is too large for a Float.");
    }
    return false;
}

bool flowt_read_float(double *result, Text *reason, const Text *line) {
    return read_decimal(result, reason, line, false);
}

bool flowt_read_float32(float *result, Text *reason, const Text *line) {
    double value;
    if (read_decimal(&value, reason, line, true)) {
        return true;
    }
    *result = (float)value;
    return false;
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

static bool is_space(char letter) {
    return letter == ' ' || (letter >= '\t' && letter <= '\r');
}

/* Counts the letters in this many bytes. Only the first byte of a letter
 * doesn't look like 10xxxxxx. */
static int64_t count_letters(const char *letters, int64_t length) {
    int64_t count = 0;
    for (int64_t at = 0; at < length; at++) {
        count += ((unsigned char)letters[at] & 0xC0) != 0x80;
    }
    return count;
}

int64_t flowt_text_length(const Text *word) {
    return count_letters(word->letters, word->length);
}

void flowt_text_lines(List *result, const Text *page) {
    start_list(result);
    const char *at = page->letters;
    const char *end = at + page->length;
    while (at < end) {
        const char *next = memchr(at, '\n', (size_t)(end - at));
        const char *stop = next == NULL ? end : next;
        int64_t length = stop - at;
        if (length > 0 && stop[-1] == '\r') {
            length--;
        }
        add_to_list(result, at, length);
        at = stop + 1;
    }
}

void flowt_text_words(List *result, const Text *line) {
    start_list(result);
    int64_t at = 0;
    while (at < line->length) {
        int64_t start = at;
        while (at < line->length && !is_space(line->letters[at])) {
            at++;
        }
        if (at > start) {
            add_to_list(result, line->letters + start, at - start);
        }
        at++;
    }
}

void flowt_text_parts(List *result, const Text *line, const Text *mark) {
    start_list(result);
    int64_t start = 0;
    for (;;) {
        int64_t at = mark->length == 0 ? -1 : find_letters(line, mark, start);
        if (at < 0) {
            break;
        }
        add_to_list(result, line->letters + start, at - start);
        start = at + mark->length;
    }
    add_to_list(result, line->letters + start, line->length - start);
}

void flowt_text_part(Text *result, const Text *word, int64_t first, int64_t last) {
    int64_t start = -1;
    int64_t position = 0;
    int64_t at = 0;
    for (; at < word->length && position <= last; position++) {
        if (position >= first && start < 0) {
            start = at;
        }
        at += letter_size(word->letters[at]);
    }
    copy_letters(result, word->letters + start, start < 0 ? 0 : at - start);
}

void flowt_text_place(MaybeInt *result, const Text *wanted, const Text *word) {
    int64_t at = find_letters(word, wanted, 0);
    result->there = at >= 0;
    if (at >= 0) {
        result->value = count_letters(word->letters, at);
    }
}

bool flowt_text_starts(const Text *word, const Text *start) {
    return word->length >= start->length &&
           memcmp(word->letters, start->letters, (size_t)start->length) == 0;
}

bool flowt_text_ends(const Text *word, const Text *end) {
    return word->length >= end->length &&
           memcmp(word->letters + word->length - end->length, end->letters,
                  (size_t)end->length) == 0;
}

void flowt_text_trimmed(Text *result, const Text *line) {
    int64_t start = 0;
    int64_t end = line->length;
    while (start < end && is_space(line->letters[start])) {
        start++;
    }
    while (end > start && is_space(line->letters[end - 1])) {
        end--;
    }
    copy_letters(result, line->letters + start, end - start);
}

/* The letter that starts here. */
static uint32_t letter_at(const char *letters) {
    const unsigned char *bytes = (const unsigned char *)letters;
    switch (letter_size(*letters)) {
    case 1: return bytes[0];
    case 2: return (bytes[0] & 0x1Fu) << 6 | (bytes[1] & 0x3Fu);
    case 3: return (bytes[0] & 0x0Fu) << 12 | (bytes[1] & 0x3Fu) << 6 | (bytes[2] & 0x3Fu);
    default:
        return (bytes[0] & 0x07u) << 18 | (bytes[1] & 0x3Fu) << 12 | (bytes[2] & 0x3Fu) << 6 |
               (bytes[3] & 0x3Fu);
    }
}

static void add_letter(Text *text, uint32_t letter) {
    char bytes[4];
    int size = letter < 0x80 ? 1 : letter < 0x800 ? 2 : letter < 0x10000 ? 3 : 4;
    for (int at = size - 1; at > 0; at--) {
        bytes[at] = (char)(0x80 | (letter & 0x3F));
        letter >>= 6;
    }
    static const unsigned char starts[] = {0, 0, 0xC0, 0xE0, 0xF0};
    bytes[0] = (char)(starts[size] | letter);
    flowt_text_add_letters(text, bytes, size);
}

/* Changes every letter that is in the table, which is in order. */
static void change_letters(Text *result, const Text *word, const Letters *table, int64_t rows,
                           bool capital) {
    flowt_text_start(result);
    char first = capital ? 'a' : 'A';
    int64_t size;
    for (int64_t at = 0; at < word->length; at += size) {
        const char *letters = word->letters + at;
        size = letter_size(*letters);
        if (size == 1) {
            char letter = *letters;
            letter = letter >= first && letter < first + 26 ? letter ^ 0x20 : letter;
            flowt_text_add_letters(result, &letter, 1);
            continue;
        }
        uint32_t letter = letter_at(letters);
        if (capital && letter == 0xDF) {
            /* The German sharp s becomes two letters. */
            flowt_text_add_letters(result, "SS", 2);
            continue;
        }
        int64_t low = 0;
        int64_t high = rows;
        while (low < high) {
            int64_t middle = (low + high) / 2;
            if (table[middle].last < letter) {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        const Letters *row = table + low;
        if (low < rows && letter >= row->first && (letter - row->first) % row->step == 0) {
            letter = (uint32_t)((int32_t)letter + row->change);
        }
        add_letter(result, letter);
    }
}

void flowt_text_uppercase(Text *result, const Text *word) {
    change_letters(result, word, to_capital, sizeof to_capital / sizeof *to_capital, true);
}

void flowt_text_lowercase(Text *result, const Text *word) {
    change_letters(result, word, to_small, sizeof to_small / sizeof *to_small, false);
}

/* Whether this is one letter of an alphabet. */
bool flowt_text_is_letter(const Text *word) {
    if (word->length == 0 || letter_size(*word->letters) != word->length) {
        return false;
    }
    uint32_t letter = letter_at(word->letters);
    if (letter < 0x80) {
        return (letter | 0x20) >= 'a' && (letter | 0x20) <= 'z';
    }
    size_t low = 0;
    size_t high = sizeof alphabets / sizeof *alphabets;
    while (low < high) {
        size_t middle = (low + high) / 2;
        if (letter < alphabets[middle].first) {
            high = middle;
        } else if (letter > alphabets[middle].last) {
            low = middle + 1;
        } else {
            return true;
        }
    }
    return false;
}

/* The number that Unicode gives the first letter, or -1 without one. */
int64_t flowt_text_unicode(const Text *word) {
    return word->length == 0 ? -1 : (int64_t)letter_at(word->letters);
}

bool flowt_text_from_unicode(Text *result, Text *reason, int64_t number) {
    if (number < 0 || number > 0x10FFFF || (number >= 0xD800 && number <= 0xDFFF)) {
        char shown[32];
        snprintf(shown, sizeof shown, "%lld", (long long)number);
        return refuse(reason, "No letter has the number ", shown, ".");
    }
    flowt_text_start(result);
    add_letter(result, (uint32_t)number);
    return false;
}

/* How many bytes the letter that starts here takes, or 0 if it isn't UTF-8. */
static int64_t whole_letter(const char *letters, int64_t length) {
    const unsigned char *bytes = (const unsigned char *)letters;
    if (bytes[0] < 0x80) {
        return 1;
    }
    int64_t size = letter_size(*letters);
    if (bytes[0] < 0xC2 || bytes[0] > 0xF4 || size > length) {
        return 0;
    }
    for (int64_t at = 1; at < size; at++) {
        if ((bytes[at] & 0xC0) != 0x80) {
            return 0;
        }
    }
    /* Too long for what it means, half of a pair, or past the last letter. */
    bool is_wrong = (bytes[0] == 0xE0 && bytes[1] < 0xA0) || (bytes[0] == 0xED && bytes[1] > 0x9F) ||
                    (bytes[0] == 0xF0 && bytes[1] < 0x90) || (bytes[0] == 0xF4 && bytes[1] > 0x8F);
    return is_wrong ? 0 : size;
}

static bool is_text(const char *letters, int64_t length) {
    for (int64_t at = 0; at < length;) {
        int64_t size = whole_letter(letters + at, length - at);
        if (size == 0) {
            return false;
        }
        at += size;
    }
    return true;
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
    flowt_text_start(result);
    for (int64_t at = 0; at < length;) {
        int64_t size = whole_letter(letters + at, length - at);
        if (size == 0) {
            flowt_text_add_letters(result, "\xEF\xBF\xBD", 3);
            at++;
        } else {
            flowt_text_add_letters(result, letters + at, size);
            at += size;
        }
    }
}

/* Files */

/* The reason for an error from the system. */
static bool refuse_system(Text *reason, const char *path, const char *done, int error) {
    switch (error) {
    case ENOENT:
    case ENOTDIR: return refuse(reason, "There is no file at ", path, ".");
    case EISDIR: return refuse(reason, "", path, " is a folder, not a file.");
    case EACCES:
    case EPERM:
    case EROFS: return refuse(reason, "This program isn't allowed to use ", path, ".");
    case ENOSPC: return refuse(reason, "The disk has no room left for ", path, ".");
    default:
        refuse(reason, "", path, " couldn't be ");
        add_words(reason, done);
        add_words(reason, ": ");
        add_words(reason, strerror(error));
        add_words(reason, ".");
        return true;
    }
}

/* The path the way the system wants it, or nothing and the reason. */
static char *system_path(const Text *path, Text *reason) {
    if (path->length == 0) {
        flowt_text_start(reason);
        add_words(reason, "The path is empty.");
        return NULL;
    }
    if (memchr(path->letters, 0, (size_t)path->length) != NULL) {
        flowt_text_start(reason);
        add_words(reason, "A path can't have the letter with number 0 in it.");
        return NULL;
    }
    char *name = resize(NULL, path->length + 1);
    memcpy(name, path->letters, (size_t)path->length);
    name[path->length] = '\0';
    return name;
}

static bool is_folder(const char *path) {
    struct stat about;
    return stat(path, &about) == 0 && S_ISDIR(about.st_mode);
}

static bool is_there(const char *path) {
    struct stat about;
    return lstat(path, &about) == 0;
}

static bool refuse_existing(Text *reason, const char *path) {
    const char *what = is_folder(path) ? "There is already a folder at " : "There is already a file at ";
    return refuse(reason, what, path, ".");
}

/* The reason why a file can't be made here. If it is because of the folder,
 * that is what the reason is about. */
static bool refuse_new(Text *reason, const char *path, const char *done, int error) {
    const char *slash = strrchr(path, '/');
    if (error == ENOENT && slash != NULL && slash != path) {
        char *folder = resize(NULL, slash - path + 1);
        memcpy(folder, path, (size_t)(slash - path));
        folder[slash - path] = '\0';
        if (!is_folder(folder)) {
            refuse(reason, "There is no folder at ", folder, ".");
            release(folder);
            return true;
        }
        release(folder);
    }
    if (error == EEXIST) {
        return refuse_existing(reason, path);
    }
    return refuse_system(reason, path, done, error);
}

static bool read_all(Text *result, const char *path, Text *reason) {
    if (is_folder(path)) {
        return refuse_system(reason, path, "read", EISDIR);
    }
    FILE *file = fopen(path, "rb");
    if (file == NULL) {
        return refuse_system(reason, path, "read", errno);
    }
    char *letters = NULL;
    int64_t length = 0;
    int64_t room = 0;
    struct stat about;
    if (fstat(fileno(file), &about) == 0 && about.st_size > 0) {
        /* One more, to see the end without growing. */
        room = (int64_t)about.st_size + 1;
        letters = resize(NULL, room);
    }
    size_t got;
    do {
        if (length == room) {
            room = room < 4096 ? 4096 : room * 2;
            letters = resize(letters, room);
        }
        got = fread(letters + length, 1, (size_t)(room - length), file);
        length += (int64_t)got;
    } while (got > 0);
    int error = ferror(file) ? errno : 0;
    fclose(file);
    if (error != 0) {
        release(letters);
        return refuse_system(reason, path, "read", error);
    }
    *result = (Text){letters, length, room};
    return false;
}

bool flowt_file_contents(Text *result, Text *reason, const Text *path) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    bool failed = read_all(result, name, reason);
    if (!failed && !is_text(result->letters, result->length)) {
        flowt_text_free(result);
        failed = refuse(reason, "What is in ", name, " isn't UTF-8 text.");
    }
    release(name);
    /* Some programs mark a file as UTF-8 with an invisible first letter. */
    if (!failed && result->length >= 3 && memcmp(result->letters, "\xEF\xBB\xBF", 3) == 0) {
        result->length -= 3;
        memmove((char *)result->letters, result->letters + 3, (size_t)result->length);
    }
    return failed;
}

/* The same for a file with anything in it, such as a picture. */
bool flowt_file_bytes(List *result, Text *reason, const Text *path) {
    char *name = system_path(path, reason);
    Text page;
    bool failed = name == NULL || read_all(&page, name, reason);
    if (!failed) {
        start_list(result);
        if (page.length > 0) {
            *result = (List){(void *)page.letters, page.length, page.room};
        } else {
            flowt_text_free(&page);
        }
    }
    release(name);
    return failed;
}

/* These two return the number of an error, or 0. */
static int write_and_close(FILE *file, const char *letters, int64_t count) {
    size_t length = (size_t)count;
    int error = length > 0 && fwrite(letters, 1, length, file) != length ? errno : 0;
    if (fclose(file) != 0 && error == 0) {
        error = errno;
    }
    return error;
}

/* Writes a file beside the real one, which then takes its place in one step. So
 * nobody ever sees half a file, and the old one stays if there is no room for
 * the new one. -1 if this isn't possible here, for example because the folder
 * takes no new files. */
static int replace_file(const char *path, const char *letters, int64_t count) {
    static int64_t number;
    struct stat old;
    bool is_new = lstat(path, &old) != 0 && errno == ENOENT;
    char *real = NULL;
    if (!is_new) {
        /* The place that a link leads to. Devices are written as they are, and
         * so are files that would lose their owner or another name. */
        real = realpath(path, NULL);
        if (real == NULL || stat(real, &old) != 0 || !S_ISREG(old.st_mode) ||
            old.st_nlink != 1 || old.st_uid != geteuid() || access(real, W_OK) != 0) {
            free(real);
            return -1;
        }
    }
    const char *target = is_new ? path : real;
    int64_t room = (int64_t)strlen(target) + 64;
    char *beside = resize(NULL, room);
    snprintf(beside, (size_t)room, "%s.%lld-%lld.new", target, (long long)getpid(),
             (long long)__atomic_add_fetch(&number, 1, __ATOMIC_RELAXED));
    int error = -1;
    int opened = open(beside, O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0666);
    FILE *file = opened < 0 ? NULL : fdopen(opened, "wb");
    if (file != NULL) {
        bool is_like_old = is_new || (fchmod(opened, old.st_mode & 07777) == 0 &&
                                      (fchown(opened, (uid_t)-1, old.st_gid) == 0));
        error = write_and_close(file, letters, count);
        if (error == 0 && (!is_like_old || rename(beside, target) != 0)) {
            error = -1;
        }
        if (error != 0) {
            unlink(beside);
        }
    } else if (opened >= 0) {
        close(opened);
        unlink(beside);
    }
    release(beside);
    free(real);
    return error;
}

static bool write_file(Text *reason, const char *letters, int64_t count, const Text *path,
                       const char *how) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    int error = *how == 'w' ? replace_file(name, letters, count) : -1;
    if (error == -1) {
        FILE *file = fopen(name, how);
        error = file == NULL ? errno : write_and_close(file, letters, count);
    }
    if (error != 0) {
        refuse_new(reason, name, "written", error);
    }
    release(name);
    return error != 0;
}

bool flowt_file_save(Text *reason, const Text *page, const Text *path) {
    return write_file(reason, page->letters, page->length, path, "wb");
}

bool flowt_file_save_bytes(Text *reason, const List *data, const Text *path) {
    return write_file(reason, (const char *)data->items, data->count, path, "wb");
}

bool flowt_file_append(Text *reason, const Text *line, const Text *path) {
    return write_file(reason, line->letters, line->length, path, "ab");
}

static int compare_texts(const void *a, const void *b) {
    return (int)flowt_text_order(a, b);
}

static void free_text(void *text) {
    flowt_text_free(text);
}

static bool list_folder(List *result, Text *reason, const Text *path, bool folders) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    DIR *folder = opendir(name);
    if (folder == NULL) {
        int error = errno;
        if (error == ENOENT) {
            refuse(reason, "There is no folder at ", name, ".");
        } else if (error == ENOTDIR) {
            refuse(reason, "", name, " is a file, not a folder.");
        } else {
            refuse_system(reason, name, "read", error);
        }
        release(name);
        return true;
    }
    start_list(result);
    bool failed = false;
    struct dirent *entry;
    while (!failed && (errno = 0, entry = readdir(folder)) != NULL) {
        const char *found = entry->d_name;
        struct stat about;
        if (strcmp(found, ".") == 0 || strcmp(found, "..") == 0) {
            continue;
        }
        /* A link that leads nowhere counts as a file. */
        bool is_one = fstatat(dirfd(folder), found, &about, 0) == 0 && S_ISDIR(about.st_mode);
        if (is_one != folders) {
            continue;
        }
        if (!is_text(found, (int64_t)strlen(found))) {
            failed = refuse(reason, "A name in ", name, " isn't UTF-8 text.");
            break;
        }
        add_to_list(result, found, (int64_t)strlen(found));
    }
    if (!failed && errno != 0) {
        failed = refuse_system(reason, name, "read", errno);
    }
    closedir(folder);
    release(name);
    if (failed) {
        flowt_list_free(result, sizeof(Text), free_text);
    } else if (result->count > 1) {
        qsort(result->items, (size_t)result->count, sizeof(Text), compare_texts);
    }
    return failed;
}

bool flowt_folder_files(List *result, Text *reason, const Text *folder) {
    return list_folder(result, reason, folder, false);
}

bool flowt_folder_folders(List *result, Text *reason, const Text *folder) {
    return list_folder(result, reason, folder, true);
}

/* What is at this path, in the way of S_IFMT. Zero if there is nothing. */
static mode_t kind_at(const Text *path) {
    Text reason;
    char *name = system_path(path, &reason);
    if (name == NULL) {
        flowt_text_free(&reason);
        return 0;
    }
    struct stat about;
    mode_t kind = stat(name, &about) == 0 ? about.st_mode & S_IFMT : 0;
    release(name);
    return kind;
}

/* Reading from a pipe with a name would wait for somebody who writes, so that is
 * no file. */
bool flowt_is_file(const Text *path) {
    return kind_at(path) == S_IFREG;
}

bool flowt_is_folder(const Text *path) {
    return kind_at(path) == S_IFDIR;
}

bool flowt_file_size(int64_t *result, Text *reason, const Text *path) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    struct stat about;
    int error = stat(name, &about) != 0 ? errno : S_ISDIR(about.st_mode) ? EISDIR : 0;
    if (error != 0) {
        refuse_system(reason, name, "read", error);
    } else {
        *result = (int64_t)about.st_size;
    }
    release(name);
    return error != 0;
}

/* Makes a copy, and leaves nothing behind if that fails. */
static bool copy_bytes(Text *reason, const char *old, const char *new) {
    struct stat about;
    int error = stat(old, &about) != 0 ? errno : S_ISDIR(about.st_mode) ? EISDIR : 0;
    FILE *from = error != 0 ? NULL : fopen(old, "rb");
    if (from == NULL) {
        return refuse_system(reason, old, "read", error != 0 ? error : errno);
    }
    /* The x makes sure that this is a new file. */
    FILE *to = fopen(new, "wbx");
    if (to == NULL) {
        error = errno;
        fclose(from);
        return refuse_new(reason, new, "written", error);
    }
    char *room = resize(NULL, 1 << 16);
    size_t got;
    while ((got = fread(room, 1, 1 << 16, from)) > 0) {
        if (fwrite(room, 1, got, to) != got) {
            break;
        }
    }
    int read_error = ferror(from) ? errno : 0;
    int write_error = ferror(to) ? errno : 0;
    fchmod(fileno(to), about.st_mode & 0777);
    if (fclose(to) != 0 && write_error == 0) {
        write_error = errno;
    }
    fclose(from);
    release(room);
    if (read_error == 0 && write_error == 0) {
        return false;
    }
    unlink(new);
    return read_error != 0 ? refuse_system(reason, old, "read", read_error)
                           : refuse_system(reason, new, "written", write_error);
}

static bool move_bytes(Text *reason, const char *old, const char *new) {
    if (is_folder(old)) {
        return refuse_system(reason, old, "moved", EISDIR);
    }
    if (!is_there(old)) {
        return refuse_system(reason, old, "moved", ENOENT);
    }
    if (is_there(new)) {
        return refuse_existing(reason, new);
    }
    if (rename(old, new) == 0) {
        return false;
    }
    if (errno != EXDEV) {
        return refuse_new(reason, new, "written", errno);
    }
    /* The new place is on another disk. */
    if (copy_bytes(reason, old, new)) {
        return true;
    }
    return unlink(old) != 0 && refuse_system(reason, old, "deleted", errno);
}

static bool with_two_paths(Text *reason, const Text *old, const Text *new,
                           bool change(Text *, const char *, const char *)) {
    char *from = system_path(old, reason);
    if (from == NULL) {
        return true;
    }
    char *to = system_path(new, reason);
    bool failed = to == NULL || change(reason, from, to);
    release(from);
    release(to);
    return failed;
}

bool flowt_file_copy(Text *reason, const Text *old, const Text *new) {
    return with_two_paths(reason, old, new, copy_bytes);
}

bool flowt_file_move(Text *reason, const Text *old, const Text *new) {
    return with_two_paths(reason, old, new, move_bytes);
}

bool flowt_file_delete(Text *reason, const Text *path) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    struct stat about;
    int error = lstat(name, &about) != 0 ? errno : S_ISDIR(about.st_mode) ? EISDIR : 0;
    if (error == 0 && unlink(name) != 0) {
        error = errno;
    }
    if (error != 0) {
        refuse_system(reason, name, "deleted", error);
    }
    release(name);
    return error != 0;
}

bool flowt_folder_make(Text *reason, const Text *path) {
    char *name = system_path(path, reason);
    if (name == NULL) {
        return true;
    }
    bool failed = false;
    /* Each folder on the way, from the outside in. */
    for (int64_t at = 1; at <= path->length && !failed; at++) {
        if (name[at] != '/' && name[at] != '\0') {
            continue;
        }
        char end = name[at];
        name[at] = '\0';
        if (mkdir(name, 0777) != 0 && !is_folder(name)) {
            failed = refuse_new(reason, name, "made", errno);
        }
        name[at] = end;
    }
    release(name);
    return failed;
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

typedef struct {
    int64_t year;
    int64_t month;
    int64_t day;
    int64_t hour;
    int64_t minute;
    int64_t second;
} Time;

enum { ONE_DAY = 24 * 60 * 60, KNOWN_DAYS = 512 };

/* How far the clock here was ahead of the one in Greenwich, in seconds. */
static int64_t find_offset(int64_t seconds) {
    time_t at = (time_t)seconds;
    struct tm parts = {0};
    return localtime_r(&at, &parts) == NULL ? 0 : (int64_t)parts.tm_gmtoff;
}

/* The same, but the system isn't asked again for a day whose clocks didn't change.
 * It lets only one thread ask at a time, so a parallel loop would wait for that. */
static int64_t clock_offset(int64_t seconds) {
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

/* What the clock here shows so many seconds after 1970 began. */
void flowt_time_at(Time *result, int64_t number) {
    /* Beyond that a year has more than six digits, and some systems give up. */
    int64_t most = INT64_C(30000000000000);
    int64_t seconds = number > most ? most : number < -most ? -most : number;
    seconds += clock_offset(seconds);
    int64_t day = seconds / ONE_DAY - (seconds % ONE_DAY < 0);
    int64_t left = seconds - day * ONE_DAY;
    /* The calendar repeats after 400 years. Its years start in March here, so that
     * the day that only some years have comes last. */
    enum { DAYS_BEFORE_1970 = 719468, DAYS_IN_400_YEARS = 146097 };
    day += DAYS_BEFORE_1970;
    int64_t turn = day / DAYS_IN_400_YEARS - (day % DAYS_IN_400_YEARS < 0);
    int64_t of_turn = day - turn * DAYS_IN_400_YEARS;
    int64_t year = (of_turn - of_turn / 1460 + of_turn / 36524 - of_turn / 146096) / 365;
    int64_t of_year = of_turn - (365 * year + year / 4 - year / 100);
    int64_t month = (5 * of_year + 2) / 153;
    *result = (Time){
        .year = year + turn * 400 + (month >= 10),
        .month = month < 10 ? month + 3 : month - 9,
        .day = of_year - (153 * month + 2) / 5 + 1,
        .hour = left / 3600,
        .minute = left / 60 % 60,
        .second = left % 60,
    };
}

void flowt_now(Time *result) {
    flowt_time_at(result, (int64_t)time(NULL));
}

/* The other way around, for the seconds that this time would be in Greenwich.
 * An hour that a clock shows twice in the autumn is the first of the two, and
 * one that it leaves out in the spring counts on from the one before. */
int64_t flowt_clock_seconds(int64_t there) {
    int64_t before = clock_offset(there - ONE_DAY);
    int64_t after = clock_offset(there + ONE_DAY);
    int64_t early = there - before;
    if (before == after || clock_offset(early) == before) {
        return early;
    }
    int64_t late = there - after;
    return clock_offset(late) == after ? late : early;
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

static uint64_t next_random(void) {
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

int64_t flowt_random(int64_t first, int64_t last) {
    if (last <= first) {
        return first;
    }
    /* How many numbers there are, less one. */
    uint64_t span = (uint64_t)last - (uint64_t)first;
    if (span == UINT64_MAX) {
        return (int64_t)next_random();
    }
    /* Leaves out the last few, so that each one is as likely as the others. */
    uint64_t count = span + 1;
    uint64_t limit = UINT64_MAX - UINT64_MAX % count;
    uint64_t number;
    do {
        number = next_random();
    } while (number >= limit);
    return (int64_t)((uint64_t)first + number % count);
}

double flowt_random_part(void) {
    return (double)(next_random() >> 11) * 0x1p-53;
}

void flowt_random_seed(int64_t number) {
    start_random((uint64_t)number);
}

void flowt_list_shuffle(List *list, int64_t size, const void *unused) {
    (void)unused;
    char *room = resize(NULL, size);
    char *items = list->items;
    for (int64_t last = list->count - 1; last > 0; last--) {
        int64_t other = flowt_random(0, last);
        memcpy(room, items + last * size, (size_t)size);
        memmove(items + last * size, items + other * size, (size_t)size);
        memcpy(items + other * size, room, (size_t)size);
    }
    release(room);
}

/* Lists */

typedef int64_t OrderItems(const void *a, const void *b);

/* Merges longer and longer stretches that are in order already. Items only move,
 * so nothing is copied or freed. */
void flowt_list_sort(List *list, int64_t size, OrderItems *order) {
    int64_t count = list->count;
    if (count < 2) {
        return;
    }
    char *from = list->items;
    char *room = list_memory(NULL, count, size);
    char *to = room;
    for (int64_t length = 1; length < count; length *= 2) {
        for (int64_t start = 0; start < count; start += length * 2) {
            int64_t middle = start + length < count ? start + length : count;
            int64_t end = middle + length < count ? middle + length : count;
            int64_t left = start;
            int64_t right = middle;
            for (int64_t at = start; at < end; at++) {
                bool is_left = left < middle && (right == end || order(from + left * size,
                                                                      from + right * size) <= 0);
                int64_t next = is_left ? left++ : right++;
                memcpy(to + at * size, from + next * size, (size_t)size);
            }
        }
        char *other = from;
        from = to;
        to = other;
    }
    if (from == room) {
        memcpy(list->items, room, (size_t)(count * size));
    }
    release(room);
}
