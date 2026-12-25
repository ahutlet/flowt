/* JSON, for library/json.flowt. The compiler describes the types that a program
 * reads and writes, and everything here goes by these descriptions. What is read
 * comes from anywhere, so nothing about it is taken for granted. */

enum {
    IS_WHOLE,
    IS_POSITIVE, /* a whole number without a sign */
    IS_DECIMAL,
    IS_BOOL,
    IS_TEXT,
    IS_LIST,
    IS_MAP,
    IS_SET,
    IS_MAYBE,
    IS_THING,
    IS_CHOICE,
    IS_OTHER,
    IS_APART,
    /* How many lists and things can be inside each other. */
    DEEPEST_JSON = 10000,
    /* The last whole number that every decimal can be. */
    EXACT_BITS = 53,
};

typedef struct Description Description;
typedef struct Reading Reading;

typedef struct {
    const char *name;
    int64_t length;
    int64_t at;
    const Description *is;
} FieldDescription;

typedef struct {
    const char *name;
    int64_t length;
    int64_t first_field;
    int64_t fields;
} ShapeDescription;

struct Description {
    int64_t what;
    int64_t size;
    /* The bytes of the number that says which shape a choice has, or where the
     * value is in one that may be missing. */
    int64_t detail;
    const Description *item; /* or the key, or what is inside */
    const Description *value;
    const FieldDescription *fields;
    int64_t field_count;
    const ShapeDescription *shapes;
    int64_t shape_count;
    const MapKind *kind;
    FreeItem *free;
    /* Adds a value to a text as JSON. Only for programs that write JSON. */
    void (*write)(Text *text, const void *value);
    /* Fills a value with what comes next in some JSON, and returns whether that failed. A new
     * value has only zeros in it. Only for programs that read JSON. */
    bool (*read)(const Text *page, Reading *now, void *value, bool is_new);
};

/* Writing. The compiler writes a function for each type. */

/* In library/json_texts.flowt. */
void flowt_add_json_text(Text *text, const Text *word);

void flowt_json_write(Text *result, const void *value, int64_t size, const Description *is) {
    (void)size;
    flowt_text_start(result);
    is->write(result, value);
}

static const Description *inside_of(const Description *is, bool *is_maybe) {
    while (is->what == IS_MAYBE || is->what == IS_APART) {
        *is_maybe |= is->what == IS_MAYBE;
        is = is->item;
    }
    return is;
}

/* What the fields of a thing can hold, for library/options.flowt. Each has a line with its
 * name, whether it can be nothing, its kind and that of its items as in the list above, and
 * the shapes of a choice. */
void flowt_json_fields(Text *result, const void *value, int64_t size, const Description *is) {
    (void)value;
    (void)size;
    flowt_text_start(result);
    for (int64_t at = 0; is->what == IS_THING && at < is->field_count; at++) {
        const FieldDescription *field = &is->fields[at];
        bool is_maybe = false;
        const Description *holds = inside_of(field->is, &is_maybe);
        bool is_list = holds->what == IS_LIST;
        const Description *item = is_list ? inside_of(holds->item, &is_maybe) : holds;
        char numbers[64];
        snprintf(numbers, sizeof numbers, " %d %d %d", is_maybe, (int)holds->what,
                 (int)item->what);
        flowt_text_add_letters(result, field->name, field->length);
        flowt_text_add_letters(result, numbers, (int64_t)strlen(numbers));
        for (int64_t which = 0; item->what == IS_CHOICE && which < item->shape_count; which++) {
            const ShapeDescription *shape = &item->shapes[which];
            /* One with values of its own can't be written as a word. */
            if (shape->fields == 0) {
                flowt_text_add_letters(result, " ", 1);
                flowt_text_add_letters(result, shape->name, shape->length);
            }
        }
        flowt_text_add_letters(result, "\n", 1);
    }
}

/* The name of an entry in a map is always a text. What isn't one becomes one. */
void flowt_json_name(Text *text, Text *shown) {
    if (shown->letters[0] == '"') {
        flowt_text_add_text(text, shown);
    } else {
        flowt_add_json_text(text, shown);
    }
    flowt_text_free(shown);
}

static int64_t whole_in(const char *value, const Description *is) {
    bool has_sign = is->what == IS_WHOLE;
    switch (is->size) {
    case 1: return has_sign ? *(const int8_t *)value : *(const uint8_t *)value;
    case 2: {
        int16_t number;
        memcpy(&number, value, sizeof number);
        return has_sign ? number : (uint16_t)number;
    }
    case 4: {
        int32_t number;
        memcpy(&number, value, sizeof number);
        return has_sign ? number : (uint32_t)number;
    }
    default: {
        int64_t number;
        memcpy(&number, value, sizeof number);
        return number;
    }
    }
}

static int64_t shape_of(const char *value, const Description *is) {
    int16_t small;
    int64_t large;
    if (is->detail == 2) {
        memcpy(&small, value, sizeof small);
        return small;
    }
    memcpy(&large, value, sizeof large);
    return large;
}

/* Reading. The compiler writes a function for each type, and library/json_reading.flowt
 * has what those call. */

/* Where it is in some JSON, and what went wrong, in the order of Reading in that file. */
struct Reading {
    int64_t here;
    int64_t depth;
    bool is_broken;
    Text why;
    Text path;
    bool has_path;
};

bool flowt_json_has_rest(const Text *page, Reading *now);
void flowt_json_reason(const Reading *now, Text *reason);
void flowt_json_add_step(const Text *name, Reading *now);
void flowt_json_add_position(int64_t position, Reading *now);

static Reading start_reading(int64_t here) {
    Reading now = {.here = here};
    flowt_text_start(&now.why);
    flowt_text_start(&now.path);
    return now;
}

/* Says why it failed, if it did. */
static bool end_reading(Reading *now, bool failed, Text *reason) {
    if (failed) {
        flowt_text_start(reason);
        flowt_json_reason(now, reason);
    }
    flowt_text_free(&now->why);
    flowt_text_free(&now->path);
    return failed;
}

/* Something is there, but it doesn't fit. */
static bool unfit(Reading *now, const char *why) {
    now->is_broken = false;
    flowt_text_free(&now->why);
    flowt_text_start(&now->why);
    add_words(&now->why, why);
    return true;
}

bool flowt_json_read(Text *reason, void *value, const Text *page, int64_t size,
                     const Description *is) {
    (void)size;
    Reading now = start_reading(0);
    bool failed = is->read(page, &now, value, false) || flowt_json_has_rest(page, &now);
    return end_reading(&now, failed, reason);
}

/* The same from a position on, which is where the path leads to. */
bool flowt_json_read_at(Text *reason, void *value, const Text *path, const Text *page, int64_t at,
                        int64_t size, const Description *is) {
    (void)size;
    Reading now = start_reading(at);
    bool failed = is->read(page, &now, value, false);
    if (path->length == 0) {
        failed = failed || flowt_json_has_rest(page, &now);
    } else if (failed) {
        flowt_json_add_step(path, &now);
    }
    return end_reading(&now, failed, reason);
}

/* The value is there already, and gets another one. After this it is as empty as
 * memory that is all zeros, which can be freed for every type. */
static void empty(char *value, const Description *is) {
    if (is->free != NULL) {
        is->free(value);
    }
    memset(value, 0, (size_t)is->size);
}

/* What was read of a new value before it went wrong. All zeros isn't something
 * that every type can have, so nothing of it stays. */
static bool gone(char *value, const Description *is) {
    empty(value, is);
    return true;
}

/* The memory of a value that is apart, which is new if there is none yet. */
static char *apart(char *value, const Description *is, bool *is_new) {
    char *inner;
    memcpy(&inner, value, sizeof inner);
    if (inner == NULL || inner == flowt_no_value) {
        inner = (char *)flowt_list_memory(1, is->item->size);
        memset(inner, 0, (size_t)is->item->size);
        memcpy(value, &inner, sizeof inner);
        *is_new = true;
    }
    return inner;
}

/* Gives a new field that wasn't there nothing, if it can have that. */
static bool can_miss(char *value, const Description *is) {
    if (is->what == IS_APART && is->item->what == IS_MAYBE) {
        const char *none = flowt_no_value;
        memcpy(value, &none, sizeof none);
        return true;
    }
    return is->what == IS_MAYBE;
}

/* Whether two names are the same but for capital letters and what is between the
 * words. Other languages write firstName or first-name for first_name. */
static bool is_same_name(const char *name, int64_t length, const char *other,
                         int64_t other_length) {
    int64_t at = 0;
    int64_t other_at = 0;
    for (;;) {
        while (at < length && (name[at] == '_' || name[at] == '-' || name[at] == ' ')) {
            at++;
        }
        while (other_at < other_length && (other[other_at] == '_' || other[other_at] == '-' ||
                                           other[other_at] == ' ')) {
            other_at++;
        }
        if (at == length || other_at == other_length) {
            return at == length && other_at == other_length;
        }
        char one = name[at++];
        char two = other[other_at++];
        one = one >= 'A' && one <= 'Z' ? (char)(one + 32) : one;
        two = two >= 'A' && two <= 'Z' ? (char)(two + 32) : two;
        if (one != two) {
            return false;
        }
    }
}

/* The number of the shape with this name. If there is none it is one too many. */
static int64_t shape_called(const Text *name, const Description *is) {
    int64_t at = 0;
    while (at < is->shape_count && !is_same_name(is->shapes[at].name, is->shapes[at].length,
                                                 name->letters, name->length)) {
        at++;
    }
    return at;
}

/* Reads JSON that is in a text of its own. What went wrong there went wrong here. Nothing may
 * come after it, or `end` says where it ended. */
static bool read_inside(const Text *page, Reading *now, void *value, const Description *is,
                        bool is_new, int64_t *end) {
    Reading inner = start_reading(0);
    bool failed = is->read(page, &inner, value, is_new);
    if (end != NULL) {
        *end = inner.here;
    } else if (!failed) {
        failed = flowt_json_has_rest(page, &inner);
    }
    flowt_text_free(&now->why);
    flowt_text_free(&now->path);
    now->why = inner.why;
    now->path = inner.path;
    now->has_path = inner.has_path;
    now->is_broken = inner.is_broken;
    return failed;
}

/* The name of an entry, as the type that the map has for them, if that isn't a text. It is
 * freed here. */
bool flowt_json_key(Reading *now, Text *name, void *key, const Description *is,
                    int64_t position) {
    bool failed = false;
    int64_t shape = is->what == IS_CHOICE ? shape_called(name, is) : 0;
    if (is->what == IS_CHOICE && shape < is->shape_count && is->shapes[shape].fields == 0) {
        memcpy(key, &shape, (size_t)is->detail);
    } else if (is->what == IS_CHOICE && shape == is->shape_count &&
               (name->length == 0 || name->letters[0] != '{')) {
        failed = unfit(now, "can't be ");
        flowt_add_json_text(&now->why, name);
        add_words(&now->why, ".");
    } else {
        /* A number, or a shape with fields, is JSON in a text. */
        int64_t end;
        failed = read_inside(name, now, key, is, true, &end);
        if (!failed && end < name->length) {
            failed = unfit(now, "has a name that doesn't fit here.");
        }
        if (failed) {
            flowt_json_add_position(position, now);
        }
    }
    flowt_text_free(name);
    return failed;
}
