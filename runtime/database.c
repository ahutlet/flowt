/* Databases, for library/database.flowt. SQLite does the work, and is built from
 * runtime/sqlite. Values go in and out by the descriptions in runtime/json.c. */

#define FLOWT_DATABASE
#include <pthread.h>
#include <time.h>

/* What this needs of sqlite3.h. These never change. */
typedef struct sqlite3 sqlite3;
typedef struct sqlite3_stmt sqlite3_stmt;
int sqlite3_open_v2(const char *path, sqlite3 **file, int flags, const char *system);
int sqlite3_close_v2(sqlite3 *file);
int sqlite3_busy_timeout(sqlite3 *file, int milliseconds);
int sqlite3_exec(sqlite3 *file, const char *words, void *each, void *given, char **error);
int sqlite3_prepare_v2(sqlite3 *file, const char *words, int length, sqlite3_stmt **query,
                       const char **rest);
int sqlite3_step(sqlite3_stmt *query);
int sqlite3_reset(sqlite3_stmt *query);
int sqlite3_finalize(sqlite3_stmt *query);
sqlite3_stmt *sqlite3_next_stmt(sqlite3 *file, sqlite3_stmt *query);
const char *sqlite3_errmsg(sqlite3 *file);
int sqlite3_get_autocommit(sqlite3 *file);
int64_t sqlite3_last_insert_rowid(sqlite3 *file);
int sqlite3_changes(sqlite3 *file);
int sqlite3_stmt_readonly(sqlite3_stmt *query);
int sqlite3_total_changes(sqlite3 *file);
void sqlite3_set_last_insert_rowid(sqlite3 *file, int64_t row);
int sqlite3_bind_parameter_count(sqlite3_stmt *query);
const char *sqlite3_bind_parameter_name(sqlite3_stmt *query, int place);
int sqlite3_bind_null(sqlite3_stmt *query, int place);
int sqlite3_bind_int64(sqlite3_stmt *query, int place, int64_t number);
int sqlite3_bind_double(sqlite3_stmt *query, int place, double number);
int sqlite3_bind_text64(sqlite3_stmt *query, int place, const char *letters, uint64_t length,
                        void (*done)(void *), unsigned char encoding);
int sqlite3_bind_blob64(sqlite3_stmt *query, int place, const void *data, uint64_t length,
                        void (*done)(void *));
int sqlite3_column_count(sqlite3_stmt *query);
const char *sqlite3_column_name(sqlite3_stmt *query, int column);
int sqlite3_column_type(sqlite3_stmt *query, int column);
int64_t sqlite3_column_int64(sqlite3_stmt *query, int column);
double sqlite3_column_double(sqlite3_stmt *query, int column);
const unsigned char *sqlite3_column_text(sqlite3_stmt *query, int column);
const void *sqlite3_column_blob(sqlite3_stmt *query, int column);
int sqlite3_column_bytes(sqlite3_stmt *query, int column);

enum {
    SQL_OK = 0,
    SQL_ROW = 100,
    SQL_DONE = 101,
    SQL_OPEN = 0x00000002 | 0x00000004 | 0x00010000, /* read, write, make, with a lock */
    SQL_UTF8 = 1,
    SQL_WHOLE = 1,
    SQL_DECIMAL = 2,
    SQL_TEXT = 3,
    SQL_BYTES = 4,
    MOST_DATABASES = 1024,
    /* How long to wait for others who use the same file, or the same database. */
    SECONDS_FOR_OTHERS = 30,
};

/* SQLite copies what it gets with this. */
#define SQL_COPY ((void (*)(void *))(intptr_t)-1)

/* An open database. The program only has a number, which says where it is in the
 * table and which of all that were there it is. */
typedef struct {
    sqlite3 *file;
    int64_t turn;
    /* Who uses it now, or has changes that aren't finished. Each thread is a
     * place of its own. */
    const void *user;
    int uses;
    /* The thread whose answer to a visitor opened it. */
    const void *answer;
} Database;

static Database databases[MOST_DATABASES];
static pthread_mutex_t databases_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t database_is_free = PTHREAD_COND_INITIALIZER;
static _Thread_local char this_thread;

/* The last row that this thread added, and how many its last SQL changed, for each database. SQLite only knows the last one of
 * all, which can be from another visitor. */
static _Thread_local struct {
    int64_t turn;
    int64_t row;
    int64_t changed;
} last_rows[MOST_DATABASES];
static _Thread_local bool has_last_rows;

static bool in_answer(void) {
#ifdef FLOWT_GUARDED
    return way_out != NULL;
#else
    return false;
#endif
}

/* For this thread alone. While it has unfinished changes, the others wait, so
 * that nothing of theirs gets into them. */
static Database *take_database(const int64_t *given, Text *reason) {
    int64_t number = *given;
    struct timespec limit;
    clock_gettime(CLOCK_REALTIME, &limit);
    limit.tv_sec += SECONDS_FOR_OTHERS;
    pthread_mutex_lock(&databases_lock);
    for (;;) {
        Database *database = number < 0 ? NULL : &databases[number % MOST_DATABASES];
        if (database == NULL || database->file == NULL ||
            database->turn != number / MOST_DATABASES) {
            pthread_mutex_unlock(&databases_lock);
            refuse(reason, "", "This database", " is closed.");
            return NULL;
        }
        if (database->user == NULL || database->user == &this_thread) {
            database->user = &this_thread;
            database->uses++;
            bool is_first = database->uses == 1;
            pthread_mutex_unlock(&databases_lock);
            if (is_first) {
                int at = (int)(number % MOST_DATABASES);
                bool is_known = last_rows[at].turn == database->turn;
                sqlite3_set_last_insert_rowid(database->file, is_known ? last_rows[at].row : 0);
            }
            return database;
        }
        if (pthread_cond_timedwait(&database_is_free, &databases_lock, &limit) != 0) {
            pthread_mutex_unlock(&databases_lock);
            refuse(reason, "", "This database",
                   " is busy with changes that nobody finishes. They need a \"commit\".");
            return NULL;
        }
    }
}

static void leave_database(Database *database) {
    int at = (int)(database - databases);
    last_rows[at].turn = database->turn;
    last_rows[at].row = sqlite3_last_insert_rowid(database->file);
    has_last_rows = true;
    pthread_mutex_lock(&databases_lock);
    database->uses--;
    if (database->uses == 0 && sqlite3_get_autocommit(database->file)) {
        database->user = NULL;
        pthread_cond_broadcast(&database_is_free);
    }
    pthread_mutex_unlock(&databases_lock);
}

/* This needs the lock. */
static void end_database(Database *database) {
    sqlite3_stmt *query;
    while ((query = sqlite3_next_stmt(database->file, NULL)) != NULL) {
        sqlite3_finalize(query);
    }
    sqlite3_close_v2(database->file);
    database->file = NULL;
    database->user = NULL;
    database->uses = 0;
    pthread_cond_broadcast(&database_is_free);
}

#ifdef FLOWT_GUARDED
/* After an answer to a visitor: closes the databases that it opened, and takes
 * back the changes that it didn't finish. It may have stopped anywhere. */
static void leave_all_databases(void) {
    if (has_last_rows) {
        memset(last_rows, 0, sizeof last_rows);
        has_last_rows = false;
    }
    pthread_mutex_lock(&databases_lock);
    for (int at = 0; at < MOST_DATABASES; at++) {
        Database *database = &databases[at];
        if (database->file == NULL) {
            continue;
        }
        if (database->answer == &this_thread) {
            end_database(database);
        } else if (database->user == &this_thread) {
            sqlite3_stmt *query;
            while ((query = sqlite3_next_stmt(database->file, NULL)) != NULL) {
                sqlite3_finalize(query);
            }
            if (!sqlite3_get_autocommit(database->file)) {
                sqlite3_exec(database->file, "rollback", NULL, NULL, NULL);
            }
            database->user = NULL;
            database->uses = 0;
            pthread_cond_broadcast(&database_is_free);
        }
    }
    pthread_mutex_unlock(&databases_lock);
}
#endif

/* What SQLite says went wrong. */
static bool refuse_sql(Text *reason, sqlite3 *file) {
    return refuse(reason, "The database says: ", sqlite3_errmsg(file), ".");
}

bool flowt_database_open(int64_t *result, Text *reason, const Text *path) {
    char name[PATH_MAX + 1];
    int error = system_path(name, path);
    if (error != 0) {
        return refuse(reason, "The database can't be opened: ", strerror(error), ".");
    }
    sqlite3 *file = NULL;
    bool works = sqlite3_open_v2(name, &file, SQL_OPEN, NULL) == SQL_OK;
    if (works) {
        sqlite3_busy_timeout(file, SECONDS_FOR_OTHERS * 1000);
        /* Only looking into the file shows whether it is a database. */
        works = sqlite3_exec(file, "pragma schema_version", NULL, NULL, NULL) == SQL_OK;
    }
    if (!works) {
        flowt_text_start(reason);
        add_words(reason, "The database ");
        add_words(reason, name);
        add_words(reason, " can't be opened: ");
        add_words(reason, file == NULL ? "out of memory" : sqlite3_errmsg(file));
        add_words(reason, ".");
        sqlite3_close_v2(file);
        return true;
    }
    pthread_mutex_lock(&databases_lock);
    int at = 0;
    while (at < MOST_DATABASES && databases[at].file != NULL) {
        at++;
    }
    if (at < MOST_DATABASES) {
        /* The first turn is 1, so that small numbers mean nothing. */
        databases[at] = (Database){.file = file,
                                   .turn = databases[at].turn + 1,
                                   .answer = in_answer() ? &this_thread : NULL};
        *result = databases[at].turn * MOST_DATABASES + at;
    }
    pthread_mutex_unlock(&databases_lock);
    if (at == MOST_DATABASES) {
        sqlite3_close_v2(file);
        return refuse(reason, "", "Too many databases",
                      " are open. Close the ones that aren't needed any more.");
    }
    return false;
}

void flowt_database_close(const int64_t *number) {
    Text reason;
    Database *database = take_database(number, &reason);
    if (database == NULL) {
        flowt_text_free(&reason);
        return;
    }
    pthread_mutex_lock(&databases_lock);
    end_database(database);
    pthread_mutex_unlock(&databases_lock);
}

/* How many rows the last statement changed. The number that SQLite has stays the same if a
 * statement changes nothing, and only the sum of all shows that. */
static int64_t new_changes(sqlite3 *file, int *sum) {
    int before = *sum;
    *sum = sqlite3_total_changes(file);
    return *sum == before ? 0 : sqlite3_changes(file);
}

static void remember_changes(const Database *database, int64_t rows) {
    last_rows[database - databases].changed = rows;
}

int64_t flowt_database_changed(const int64_t *number) {
    if (*number < 0) {
        return 0;
    }
    int at = (int)(*number % MOST_DATABASES);
    return last_rows[at].turn == *number / MOST_DATABASES ? last_rows[at].changed : 0;
}

int64_t flowt_database_last(const int64_t *number) {
    Text reason;
    Database *database = take_database(number, &reason);
    if (database == NULL) {
        flowt_text_free(&reason);
        return 0;
    }
    int64_t last = sqlite3_last_insert_rowid(database->file);
    leave_database(database);
    return last;
}

/* Values on their way in */

static bool is_bytes(const Description *is) {
    return is->what == IS_LIST && is->item->what == IS_POSITIVE && is->item->size == 1;
}

/* What has parts with names. */
static bool has_names(const Description *is) {
    return is->what == IS_THING || (is->what == IS_MAP && is->item->what == IS_TEXT);
}

static bool put_value(sqlite3_stmt *query, int place, const char *value, const Description *is,
                      Text *reason) {
    int status;
    switch (is->what) {
    case IS_MAYBE:
        if (!*(const bool *)value) {
            sqlite3_bind_null(query, place);
            return false;
        }
        return put_value(query, place, value + is->detail, is->item, reason);
    case IS_WHOLE:
    case IS_POSITIVE: {
        int64_t number = whole_in(value, is);
        if (is->what == IS_POSITIVE && number < 0) {
            return refuse(reason, "", "A database", " can't have numbers over 9223372036854775807.");
        }
        status = sqlite3_bind_int64(query, place, number);
        break;
    }
    case IS_DECIMAL: {
        double number;
        float small;
        if (is->size == 4) {
            memcpy(&small, value, sizeof small);
            number = small;
        } else {
            memcpy(&number, value, sizeof number);
        }
        status = sqlite3_bind_double(query, place, number);
        break;
    }
    case IS_BOOL: status = sqlite3_bind_int64(query, place, *(const bool *)value); break;
    case IS_TEXT: {
        const Text *text = (const Text *)value;
        const char *letters = text->length == 0 ? "" : text->letters;
        status = sqlite3_bind_text64(query, place, letters, (uint64_t)text->length, SQL_COPY,
                                     SQL_UTF8);
        break;
    }
    default: {
        const List *list = (const List *)value;
        if (is_bytes(is)) {
            status = sqlite3_bind_blob64(query, place, list->count == 0 ? "" : list->items,
                                         (uint64_t)list->count, SQL_COPY);
            break;
        }
        /* The name of a shape alone needs no quotes, so that a query can look
         * for it. Everything else is JSON. */
        if (is->what == IS_CHOICE && is->shapes[shape_of(value, is)].fields == 0) {
            const ShapeDescription *shape = &is->shapes[shape_of(value, is)];
            status = sqlite3_bind_text64(query, place, shape->name, (uint64_t)shape->length,
                                         SQL_COPY, SQL_UTF8);
            break;
        }
        Text page;
        flowt_text_start(&page);
        is->write(&page, value);
        status = sqlite3_bind_text64(query, place, page.letters, (uint64_t)page.length, SQL_COPY,
                                     SQL_UTF8);
        flowt_text_free(&page);
    }
    }
    return status != SQL_OK && refuse(reason, "", "This value", " is too large for a database.");
}

static bool refuse_count(Text *reason, int64_t needed, int64_t given) {
    flowt_text_start(reason);
    add_words(reason, "This SQL needs ");
    flowt_text_add_whole(reason, needed, true);
    add_words(reason, needed == 1 ? " value, and gets " : " values, and gets ");
    flowt_text_add_whole(reason, given, true);
    add_words(reason, ".");
    return true;
}

/* The value that goes in for ":name". Nothing if there is none. */
static const char *named_value(const char *value, const Description *is, const char *name,
                               const Description **found) {
    int64_t length = (int64_t)strlen(name);
    if (is->what == IS_THING) {
        for (int64_t at = 0; at < is->field_count; at++) {
            const FieldDescription *field = &is->fields[at];
            if (is_same_name(field->name, field->length, name, length)) {
                *found = field->is;
                return value + field->at;
            }
        }
        return NULL;
    }
    int64_t at = 0;
    const char *entry;
    while ((entry = flowt_map_next((const Map *)value, &at, is->kind)) != NULL) {
        const Text *key = (const Text *)(entry + is->kind->key_at);
        if (is_same_name(key->letters, key->length, name, length)) {
            *found = is->value;
            return entry + is->kind->value_at;
        }
    }
    return NULL;
}

/* Puts a value into the places of a query. The fields of a thing and the
 * entries of a map go where their names are. A "?" has none, so those get the
 * fields or the items of a list in their order. */
static bool put_values(sqlite3_stmt *query, const char *value, const Description *is,
                       Text *reason) {
    int places = sqlite3_bind_parameter_count(query);
    if (!has_names(is) && (is->what != IS_LIST || is_bytes(is))) {
        return places != 1 ? refuse_count(reason, places, 1)
                           : put_value(query, 1, value, is, reason);
    }
    int without_name = 0;
    for (int place = 1; place <= places; place++) {
        const char *name = sqlite3_bind_parameter_name(query, place);
        without_name += name == NULL || *name == '?';
    }
    int64_t count = is->what == IS_LIST    ? ((const List *)value)->count
                    : is->what == IS_THING ? is->field_count
                                           : ((const Map *)value)->count;
    if ((without_name > 0 || is->what == IS_LIST) && count != places) {
        return refuse_count(reason, places, count);
    }
    int64_t next = 0;
    for (int place = 1; place <= places; place++) {
        const char *name = sqlite3_bind_parameter_name(query, place);
        const Description *part = NULL;
        const char *found;
        if (is->what == IS_LIST) {
            part = is->item;
            found = (const char *)((const List *)value)->items + (place - 1) * part->size;
        } else if (name == NULL || *name == '?') {
            if (is->what == IS_THING) {
                part = is->fields[place - 1].is;
                found = value + is->fields[place - 1].at;
            } else {
                part = is->value;
                found = flowt_map_next((const Map *)value, &next, is->kind) + is->kind->value_at;
            }
        } else {
            found = named_value(value, is, name + 1, &part);
            if (found == NULL) {
                return refuse(reason, "There is no value for ", name, " here.");
            }
        }
        if (put_value(query, place, found, part, reason)) {
            return true;
        }
    }
    return false;
}

/* Rows on their way out */

static const char *kind_of_column(int kind) {
    switch (kind) {
    case SQL_WHOLE:
    case SQL_DECIMAL: return "a number";
    case SQL_TEXT: return "a text";
    case SQL_BYTES: return "a list of bytes";
    default: return "empty";
    }
}

static bool wrong_column(Reading *now, int kind, const char *wanted) {
    char why[96];
    snprintf(why, sizeof why, "is %s, and not %s.", kind_of_column(kind), wanted);
    return unfit(now, why);
}

/* A value is there already, and gets the one of this column. */
static bool read_column(Reading *now, sqlite3_stmt *query, int column, char *value,
                        const Description *is) {
    int kind = sqlite3_column_type(query, column);
    bool is_number = kind == SQL_WHOLE || kind == SQL_DECIMAL;
    switch (is->what) {
    case IS_MAYBE:
        if (kind != SQL_WHOLE && kind != SQL_DECIMAL && kind != SQL_TEXT && kind != SQL_BYTES) {
            empty(value, is);
            return false;
        }
        if (!*(const bool *)value) {
            memset(value, 0, (size_t)is->size);
            *(bool *)value = true;
            return read_column(now, query, column, value + is->detail, is->item) &&
                   gone(value, is);
        }
        return read_column(now, query, column, value + is->detail, is->item);
    case IS_APART: {
        bool is_new;
        return read_column(now, query, column, apart(value, is, &is_new), is->item);
    }
    case IS_BOOL: {
        int64_t number = is_number ? sqlite3_column_int64(query, column) : 2;
        if (kind != SQL_WHOLE || number < 0 || number > 1) {
            return is_number ? unfit(now, "is a number that isn't 0 or 1.")
                             : wrong_column(now, kind, "true or false");
        }
        *(bool *)value = number == 1;
        return false;
    }
    case IS_WHOLE:
    case IS_POSITIVE: {
        if (!is_number) {
            return wrong_column(now, kind, "a number");
        }
        int64_t number = sqlite3_column_int64(query, column);
        if (kind == SQL_DECIMAL) {
            double decimal = sqlite3_column_double(query, column);
            double most = (double)(INT64_C(1) << EXACT_BITS);
            if (!(decimal >= -most && decimal <= most)) {
                return unfit(now, "is a number that doesn't fit here.");
            }
            if ((double)number != decimal) {
                return unfit(now, "isn't a whole number.");
            }
        }
        int bits = (int)is->size * 8;
        bool fits = is->what == IS_POSITIVE
                        ? number >= 0 && (bits == 64 || number >> bits == 0)
                        : bits == 64 || (number >= -(INT64_C(1) << (bits - 1)) &&
                                         number < INT64_C(1) << (bits - 1));
        if (!fits) {
            return unfit(now, "is a number that doesn't fit here.");
        }
        /* The smallest bytes come first on every machine that Flowt builds for. */
        memcpy(value, &number, (size_t)is->size);
        return false;
    }
    case IS_DECIMAL: {
        if (!is_number) {
            return wrong_column(now, kind, "a number");
        }
        double number = sqlite3_column_double(query, column);
        float small = (float)number;
        memcpy(value, is->size == 4 ? (const void *)&small : (const void *)&number,
               (size_t)is->size);
        return false;
    }
    default: break;
    }
    if (is_bytes(is) && kind == SQL_BYTES) {
        const char *data = (const char *)sqlite3_column_blob(query, column);
        int64_t length = sqlite3_column_bytes(query, column);
        empty(value, is);
        list_of_bytes((List *)value, data, length);
        return false;
    }
    if (kind != SQL_TEXT || is_bytes(is)) {
        return wrong_column(now, kind,
                            is->what == IS_TEXT ? "a text"
                            : is_bytes(is)      ? "a list of bytes"
                                                : "a text with JSON");
    }
    const char *letters = (const char *)sqlite3_column_text(query, column);
    int64_t length = sqlite3_column_bytes(query, column);
    if (letters == NULL || !is_text(letters, length)) {
        return unfit(now, "isn't text in UTF-8.");
    }
    if (is->what == IS_TEXT) {
        empty(value, is);
        copy_letters((Text *)value, letters, length);
        return false;
    }
    Text page;
    copy_letters(&page, letters, length);
    bool failed;
    if (is->what == IS_CHOICE && (length == 0 || *letters != '{')) {
        /* The name of a shape, without quotes. */
        Text name;
        flowt_text_start(&name);
        flowt_add_json_text(&name, &page);
        failed = read_inside(&name, now, value, is, false, NULL);
        flowt_text_free(&name);
    } else {
        failed = read_inside(&page, now, value, is, false, NULL);
    }
    flowt_text_free(&page);
    return failed;
}

/* A row goes into a thing or a map by the names of its columns, and into
 * anything else with its first column. */
static bool read_row(Reading *now, sqlite3_stmt *query, char *value, const Description *is,
                     bool is_new) {
    int columns = sqlite3_column_count(query);
    if (is->what == IS_THING) {
        for (int64_t at = 0; at < is->field_count; at++) {
            const FieldDescription *field = &is->fields[at];
            const Text field_name = {field->name, field->length, LETTERS_IN_PROGRAM};
            int column = 0;
            while (column < columns) {
                const char *name = sqlite3_column_name(query, column);
                if (name != NULL && is_same_name(field->name, field->length, name,
                                                 (int64_t)strlen(name))) {
                    break;
                }
                column++;
            }
            if (column < columns) {
                if (read_column(now, query, column, value + field->at, field->is)) {
                    flowt_json_add_step(&field_name, now);
                    return true;
                }
            } else if (is_new && !can_miss(value + field->at, field->is)) {
                unfit(now, "has no column.");
                flowt_json_add_step(&field_name, now);
                return true;
            }
        }
        return false;
    }
    if (has_names(is)) {
        empty(value, is);
        for (int column = 0; column < columns; column++) {
            const char *name = sqlite3_column_name(query, column);
            name = name == NULL ? "" : name;
            Text key;
            copy_outside(&key, name, (int64_t)strlen(name));
            char *held = resize(NULL, is->value->size);
            memset(held, 0, (size_t)is->value->size);
            bool failed = read_column(now, query, column, held, is->value);
            if (!failed) {
                flowt_map_store((Map *)value, &key, held, is->kind);
            } else if (is->value->free != NULL) {
                is->value->free(held);
            }
            release(held);
            if (failed) {
                flowt_json_add_step(&key, now);
            }
            flowt_text_free(&key);
            if (failed) {
                return true;
            }
        }
        return false;
    }
    return read_column(now, query, 0, value, is);
}

/* Reads what the query gives into a value: a list gets all rows, and anything
 * else the first one. */
static bool read_rows(sqlite3 *file, sqlite3_stmt *query, char *value, const Description *is,
                      Reading *now, Text *reason) {
    int status = sqlite3_step(query);
    if (is->what == IS_LIST && !is_bytes(is)) {
        List *list = (List *)value;
        empty(value, is);
        for (; status == SQL_ROW; status = sqlite3_step(query)) {
            if (list->count == list->room) {
                flowt_list_grow(list, is->item->size);
            }
            char *item = (char *)list->items + list->count * is->item->size;
            memset(item, 0, (size_t)is->item->size);
            list->count++;
            if (read_row(now, query, item, is->item, true)) {
                list->count--;
                flowt_json_add_position(list->count, now);
                return gone(item, is->item);
            }
        }
        return status != SQL_DONE && refuse_sql(reason, file);
    }
    if (status != SQL_ROW) {
        if (status != SQL_DONE) {
            return refuse_sql(reason, file);
        }
        if (is->what == IS_MAYBE) {
            empty(value, is);
            return false;
        }
        return refuse(reason, "", "There is no row", " for this.");
    }
    if (is->what == IS_MAYBE && has_names(is->item)) {
        bool is_new = !*(const bool *)value;
        if (is_new) {
            memset(value, 0, (size_t)is->size);
        }
        *(bool *)value = true;
        return read_row(now, query, value + is->detail, is->item, is_new) &&
               (!is_new || gone(value, is));
    }
    return read_row(now, query, value, is, false);
}

/* The reason comes from the database, or from a value that doesn't fit. */
static bool read_all_rows(sqlite3 *file, sqlite3_stmt *query, char *value, const Description *is,
                          Text *reason) {
    Reading now = start_reading(0);
    bool failed = read_rows(file, query, value, is, &now, reason);
    bool is_ours = failed && now.why.length > 0;
    return end_reading(&now, is_ours, reason) || failed;
}

/* Running */

/* Makes a query of one statement. `rest` is what comes after it. */
static bool new_query(sqlite3 *file, const char *words, const char *end, sqlite3_stmt **query,
                      const char **rest, Text *reason) {
    if (end - words > INT32_MAX) {
        return refuse(reason, "", "This SQL", " is too long.");
    }
    *query = NULL;
    *rest = end;
    return sqlite3_prepare_v2(file, words, (int)(end - words), query, rest) != SQL_OK &&
           refuse_sql(reason, file);
}

/* The only statement in a text. */
static bool only_query(sqlite3 *file, const Text *words, sqlite3_stmt **query, Text *reason) {
    const char *end = words->letters + words->length;
    const char *rest;
    if (new_query(file, words->letters, end, query, &rest, reason)) {
        return true;
    }
    if (*query == NULL) {
        return refuse(reason, "", "This SQL", " is empty.");
    }
    sqlite3_stmt *second;
    if (new_query(file, rest, end, &second, &rest, reason)) {
        return true;
    }
    if (second != NULL) {
        sqlite3_finalize(second);
        return refuse(reason, "", "This SQL",
                      " has more than one statement. Only run_sql can do several at once.");
    }
    return false;
}

static bool run_to_end(sqlite3 *file, sqlite3_stmt *query, Text *reason) {
    int status;
    do {
        status = sqlite3_step(query);
    } while (status == SQL_ROW);
    return status != SQL_DONE && refuse_sql(reason, file);
}

/* Every statement in a text, one after the other. */
bool flowt_database_run(Text *reason, const Text *words, const int64_t *number) {
    Database *database = take_database(number, reason);
    if (database == NULL) {
        return true;
    }
    const char *at = words->letters;
    const char *end = at + words->length;
    bool failed = false;
    int sum = sqlite3_total_changes(database->file);
    int64_t rows = 0;
    while (!failed && at < end) {
        sqlite3_stmt *query;
        const char *rest;
        failed = new_query(database->file, at, end, &query, &rest, reason);
        if (!failed && query != NULL && sqlite3_bind_parameter_count(query) > 0) {
            failed = refuse(reason, "", "This SQL",
                            " has places for values. run_sql_with fills them.");
        }
        failed = failed || (query != NULL && run_to_end(database->file, query, reason));
        sqlite3_finalize(query);
        rows += new_changes(database->file, &sum);
        at = rest;
    }
    remember_changes(database, failed ? 0 : rows);
    leave_database(database);
    return failed;
}

/* One statement with values. With a list of things that is once for each of
 * them, and all of them count or none. */
static bool run_with(sqlite3 *file, const char *value, const Description *is, const Text *words,
                     int64_t *rows, Text *reason) {
    int sum = sqlite3_total_changes(file);
    sqlite3_stmt *query = NULL;
    bool failed = only_query(file, words, &query, reason);
    if (!failed && is->what == IS_LIST && has_names(is->item)) {
        const List *list = (const List *)value;
        failed = sqlite3_exec(file, "savepoint flowt", NULL, NULL, NULL) != SQL_OK &&
                 refuse_sql(reason, file);
        bool has_begun = !failed;
        for (int64_t at = 0; !failed && at < list->count; at++) {
            const char *item = (const char *)list->items + at * is->item->size;
            failed = put_values(query, item, is->item, reason) || run_to_end(file, query, reason);
            sqlite3_reset(query);
            *rows += new_changes(file, &sum);
        }
        if (has_begun) {
            /* What was open before all this stays open. */
            const char *end = failed ? "rollback to flowt; release flowt" : "release flowt";
            if (sqlite3_exec(file, end, NULL, NULL, NULL) != SQL_OK && !failed) {
                failed = refuse_sql(reason, file);
                sqlite3_exec(file, "rollback to flowt; release flowt", NULL, NULL, NULL);
            }
        }
    } else if (!failed) {
        failed = put_values(query, value, is, reason) || run_to_end(file, query, reason);
    }
    sqlite3_finalize(query);
    *rows = failed ? 0 : *rows + new_changes(file, &sum);
    return failed;
}

bool flowt_database_run_with(Text *reason, const void *value, const Text *words,
                             const int64_t *number, int64_t size, const Description *is) {
    (void)size;
    Database *database = take_database(number, reason);
    if (database == NULL) {
        return true;
    }
    int64_t rows = 0;
    bool failed = run_with(database->file, (const char *)value, is, words, &rows, reason);
    remember_changes(database, rows);
    leave_database(database);
    return failed;
}

static bool read_with(const int64_t *number, const Text *words, const void *value,
                      const Description *is, void *result, const Description *becomes,
                      Text *reason) {
    Database *database = take_database(number, reason);
    if (database == NULL) {
        return true;
    }
    sqlite3_stmt *query = NULL;
    bool failed = only_query(database->file, words, &query, reason);
    if (!failed && is != NULL) {
        failed = put_values(query, (const char *)value, is, reason);
    } else if (!failed && sqlite3_bind_parameter_count(query) > 0) {
        failed = refuse(reason, "", "This SQL", " has places for values. read_rows_with fills them.");
    }
    if (!failed && sqlite3_column_count(query) == 0) {
        failed = refuse(reason, "", "This SQL", " gives no rows. run_sql is for that.");
    }
    int sum = sqlite3_total_changes(database->file);
    failed = failed ||
             read_all_rows(database->file, query, (char *)result, becomes, reason);
    /* "insert ... returning id" reads and changes. */
    bool changes = query != NULL && !sqlite3_stmt_readonly(query);
    sqlite3_finalize(query);
    if (changes) {
        remember_changes(database, new_changes(database->file, &sum));
    }
    leave_database(database);
    return failed;
}

bool flowt_database_read(Text *reason, void *result, const Text *words, const int64_t *number,
                         int64_t size, const Description *is) {
    (void)size;
    return read_with(number, words, NULL, NULL, result, is, reason);
}

bool flowt_database_read_with(Text *reason, void *result, const void *value, const Text *words,
                              const int64_t *number, int64_t result_size,
                              const Description *becomes, int64_t size, const Description *is) {
    (void)result_size;
    (void)size;
    return read_with(number, words, value, is, result, becomes, reason);
}
