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
};

/* Writing */

static void write_json(Text *out, const char *value, const Description *is);
static int64_t shape_of(const char *value, const Description *is);
static int64_t shape_called(const Text *name, const Description *is);

static void write_letters(Text *out, const char *letters, int64_t length) {
    flowt_text_add_letters(out, "\"", 1);
    int64_t start = 0;
    for (int64_t at = 0; at <= length; at++) {
        unsigned char letter = at == length ? 0 : (unsigned char)letters[at];
        if (at < length && letter >= 0x20 && letter != '"' && letter != '\\') {
            continue;
        }
        flowt_text_add_letters(out, letters + start, at - start);
        start = at + 1;
        if (at == length) {
            break;
        }
        char written[8];
        switch (letter) {
        case '"': add_words(out, "\\\""); break;
        case '\\': add_words(out, "\\\\"); break;
        case '\n': add_words(out, "\\n"); break;
        case '\r': add_words(out, "\\r"); break;
        case '\t': add_words(out, "\\t"); break;
        default:
            snprintf(written, sizeof written, "\\u%04x", letter);
            add_words(out, written);
        }
    }
    flowt_text_add_letters(out, "\"", 1);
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

static void write_json_decimal(Text *out, const char *value, const Description *is) {
    double number;
    if (is->size == 4) {
        float small;
        memcpy(&small, value, sizeof small);
        number = small;
    } else {
        memcpy(&number, value, sizeof number);
    }
    if (__builtin_isfinite(number)) {
        flowt_text_add_decimal(out, number, is->size == 4);
    } else {
        /* JSON has no word for these. */
        add_words(out, "null");
    }
}

/* The name of an entry is always a text. */
static void write_key(Text *out, const char *key, const Description *is) {
    if (is->what == IS_CHOICE && is->shapes[shape_of(key, is)].fields == 0) {
        write_json(out, key, is);
        return;
    }
    if (is->what == IS_TEXT) {
        const Text *text = (const Text *)key;
        write_letters(out, text->letters, text->length);
        return;
    }
    Text shown;
    flowt_text_start(&shown);
    write_json(&shown, key, is);
    write_letters(out, shown.letters, shown.length);
    flowt_text_free(&shown);
}

static void write_fields(Text *out, const char *value, const FieldDescription *fields,
                         int64_t count) {
    flowt_text_add_letters(out, "{", 1);
    for (int64_t at = 0; at < count; at++) {
        if (at > 0) {
            add_words(out, ", ");
        }
        write_letters(out, fields[at].name, fields[at].length);
        add_words(out, ": ");
        write_json(out, value + fields[at].at, fields[at].is);
    }
    flowt_text_add_letters(out, "}", 1);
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

static void write_json(Text *out, const char *value, const Description *is) {
    switch (is->what) {
    case IS_WHOLE:
    case IS_POSITIVE:
        flowt_text_add_whole(out, whole_in(value, is), is->what == IS_WHOLE);
        break;
    case IS_DECIMAL: write_json_decimal(out, value, is); break;
    case IS_BOOL: add_words(out, *(const bool *)value ? "true" : "false"); break;
    case IS_TEXT: {
        const Text *text = (const Text *)value;
        write_letters(out, text->letters, text->length);
        break;
    }
    case IS_LIST: {
        const List *list = (const List *)value;
        flowt_check_depth();
        flowt_text_add_letters(out, "[", 1);
        for (int64_t at = 0; at < list->count; at++) {
            if (at > 0) {
                add_words(out, ", ");
            }
            write_json(out, (const char *)list->items + at * is->item->size, is->item);
        }
        flowt_text_add_letters(out, "]", 1);
        break;
    }
    case IS_MAP:
    case IS_SET: {
        const Map *map = (const Map *)value;
        bool is_set = is->what == IS_SET;
        flowt_check_depth();
        add_words(out, is_set ? "[" : "{");
        int64_t at = 0;
        const char *before = "";
        const char *entry;
        while ((entry = flowt_map_next(map, &at, is->kind)) != NULL) {
            add_words(out, before);
            before = ", ";
            if (is_set) {
                write_json(out, entry + is->kind->key_at, is->item);
            } else {
                write_key(out, entry + is->kind->key_at, is->item);
                add_words(out, ": ");
                write_json(out, entry + is->kind->value_at, is->value);
            }
        }
        add_words(out, is_set ? "]" : "}");
        break;
    }
    case IS_MAYBE:
        if (*(const bool *)value) {
            write_json(out, value + is->detail, is->item);
        } else {
            add_words(out, "null");
        }
        break;
    case IS_THING: write_fields(out, value, is->fields, is->field_count); break;
    case IS_CHOICE: {
        const ShapeDescription *shape = &is->shapes[shape_of(value, is)];
        if (shape->fields == 0) {
            write_letters(out, shape->name, shape->length);
            break;
        }
        flowt_text_add_letters(out, "{", 1);
        write_letters(out, shape->name, shape->length);
        add_words(out, ": ");
        write_fields(out, value, is->fields + shape->first_field, shape->fields);
        flowt_text_add_letters(out, "}", 1);
        break;
    }
    case IS_APART:
        flowt_check_depth();
        write_json(out, *(const char *const *)value, is->item);
        break;
    default: add_words(out, "null");
    }
}

void flowt_json_write(Text *result, const void *value, int64_t size, const Description *is) {
    (void)size;
    flowt_text_start(result);
    write_json(result, (const char *)value, is);
}

/* Reading */

/* The way to a value, for the reason of a failure: `animals[2].age`. */
typedef struct JsonStep {
    const struct JsonStep *outer;
    /* The name of a field, or NULL for an item with this position. */
    const char *name;
    int64_t length;
    int64_t position;
} JsonStep;

typedef struct {
    const char *start;
    const char *at;
    const char *end;
    int depth;
    Text *reason;
} Json;

static bool no_such_shape(Json *json, const JsonStep *step, Text *name);

/* These two return true, as everything that can fail does then. */
static bool broken(Json *json) {
    int64_t line = 1;
    for (const char *at = json->start; at < json->at; at++) {
        line += *at == '\n';
    }
    flowt_text_start(json->reason);
    if (json->at >= json->end) {
        add_words(json->reason, "This JSON ends too early.");
        return true;
    }
    if (*json->at == '\n' || *json->at == '\r') {
        add_words(json->reason, "A text in this JSON has no end, on line ");
        flowt_text_add_whole(json->reason, line, true);
        add_words(json->reason, ".");
        return true;
    }
    add_words(json->reason, "This isn't right in JSON, on line ");
    flowt_text_add_whole(json->reason, line, true);
    add_words(json->reason, ": ");
    /* As much of the line as says where it is. */
    int64_t length = 0;
    while (json->at + length < json->end && json->at[length] != '\n' && length < 40) {
        int64_t size = letter_size(json->at[length]);
        length += size;
    }
    flowt_text_add_letters(json->reason, json->at, length);
    return true;
}

static void add_step(Text *text, const JsonStep *step) {
    if (step->outer != NULL) {
        add_step(text, step->outer);
    }
    if (step->name == NULL) {
        flowt_text_add_letters(text, "[", 1);
        flowt_text_add_whole(text, step->position, true);
        flowt_text_add_letters(text, "]", 1);
        return;
    }
    if (text->length > 0) {
        flowt_text_add_letters(text, ".", 1);
    }
    flowt_text_add_letters(text, step->name, step->length);
}

static bool unfit(Json *json, const JsonStep *step, const char *why) {
    flowt_text_start(json->reason);
    if (step == NULL) {
        add_words(json->reason, "This");
    } else {
        add_step(json->reason, step);
    }
    add_words(json->reason, " ");
    add_words(json->reason, why);
    return true;
}

static void skip_space(Json *json) {
    while (json->at < json->end &&
           (*json->at == ' ' || *json->at == '\n' || *json->at == '\t' || *json->at == '\r')) {
        json->at++;
    }
}

/* Goes past this sign, if it comes next. */
static bool takes(Json *json, char sign) {
    skip_space(json);
    if (json->at < json->end && *json->at == sign) {
        json->at++;
        return true;
    }
    return false;
}

static bool needs(Json *json, char sign) {
    return !takes(json, sign) && broken(json);
}

/* What comes next, by its first letter. */
static char next_sign(Json *json) {
    skip_space(json);
    return json->at < json->end ? *json->at : '\0';
}

static bool has_more(Json *json) {
    skip_space(json);
    return json->at < json->end;
}

static const char *kind_of(char sign) {
    switch (sign) {
    case '"': return "a text";
    case '[': return "a list";
    case '{': return "a thing with fields";
    case 't':
    case 'f': return "true or false";
    case 'n': return "empty";
    default: return "a number";
    }
}

static bool reads_word(Json *json, const char *word) {
    size_t length = strlen(word);
    if ((size_t)(json->end - json->at) < length || memcmp(json->at, word, length) != 0) {
        return broken(json);
    }
    json->at += length;
    return false;
}

static bool is_digit_at(const Json *json) {
    return json->at < json->end && *json->at >= '0' && *json->at <= '9';
}

static bool read_digits(Json *json) {
    if (!is_digit_at(json)) {
        return broken(json);
    }
    while (is_digit_at(json)) {
        json->at++;
    }
    return false;
}

static bool skip_number(Json *json, bool *is_whole) {
    *is_whole = true;
    if (json->at < json->end && *json->at == '-') {
        json->at++;
    }
    bool starts_with_zero = json->at < json->end && *json->at == '0';
    if (starts_with_zero) {
        json->at++;
        if (is_digit_at(json)) {
            return broken(json);
        }
    } else if (read_digits(json)) {
        return true;
    }
    if (json->at < json->end && *json->at == '.') {
        *is_whole = false;
        json->at++;
        if (read_digits(json)) {
            return true;
        }
    }
    if (json->at < json->end && (*json->at == 'e' || *json->at == 'E')) {
        *is_whole = false;
        json->at++;
        if (json->at < json->end && (*json->at == '+' || *json->at == '-')) {
            json->at++;
        }
        return read_digits(json);
    }
    return false;
}

/* Four digits after "\u". */
static bool read_code(Json *json, uint32_t *code) {
    *code = 0;
    for (int digit = 0; digit < 4; digit++) {
        char letter = json->at < json->end ? *json->at : '\0';
        uint32_t value;
        if (letter >= '0' && letter <= '9') {
            value = (uint32_t)(letter - '0');
        } else if ((letter | 0x20) >= 'a' && (letter | 0x20) <= 'f') {
            value = (uint32_t)((letter | 0x20) - 'a' + 10);
        } else {
            return broken(json);
        }
        *code = *code * 16 + value;
        json->at++;
    }
    return false;
}

/* A letter that is written as "\u00e9", or as two of these. */
static bool read_escaped_letter(Json *json, Text *text) {
    uint32_t code;
    if (read_code(json, &code)) {
        return true;
    }
    if (code >= 0xD800 && code < 0xDC00 && json->end - json->at >= 2 && json->at[0] == '\\' &&
        json->at[1] == 'u') {
        const char *before = json->at;
        uint32_t second;
        json->at += 2;
        if (read_code(json, &second)) {
            return true;
        }
        if (second >= 0xDC00 && second < 0xE000) {
            code = 0x10000 + ((code - 0xD800) << 10) + (second - 0xDC00);
        } else {
            json->at = before;
        }
    }
    /* Half a letter is none. */
    add_letter(text, code >= 0xD800 && code < 0xE000 ? 0xFFFD : code);
    return false;
}

/* Reads a text into a new one. That is freed here if it fails. */
static bool read_text(Json *json, Text *text) {
    if (needs(json, '"')) {
        return true;
    }
    flowt_text_start(text);
    for (;;) {
        const char *start = json->at;
        while (json->at < json->end && *json->at != '"' && *json->at != '\\' &&
               (unsigned char)*json->at >= 0x20) {
            json->at++;
        }
        flowt_text_add_letters(text, start, json->at - start);
        bool failed = false;
        if (json->at < json->end && *json->at == '"') {
            json->at++;
            return false;
        }
        if (json->end - json->at < 2 || *json->at != '\\') {
            failed = broken(json);
        } else {
            static const char written[] = "\"\\/bfnrt";
            static const char meant[] = "\"\\/\b\f\n\r\t";
            char letter = json->at[1];
            const char *found = letter == '\0' ? NULL : strchr(written, letter);
            if (letter == 'u') {
                json->at += 2;
                failed = read_escaped_letter(json, text);
            } else if (found != NULL) {
                json->at += 2;
                flowt_text_add_letters(text, &meant[found - written], 1);
            } else {
                failed = broken(json);
            }
        }
        if (failed) {
            flowt_text_free(text);
            return true;
        }
    }
}

static bool goes_deeper(Json *json, const JsonStep *step) {
    json->depth++;
    bool is_full = (char *)__builtin_frame_address(0) < flowt_stack_limit;
    return (is_full || json->depth > DEEPEST_JSON) &&
           unfit(json, step, "has too much inside each other.");
}

/* Goes past any value, and makes sure that it is right. */
static bool skip_value(Json *json) {
    char sign = next_sign(json);
    bool is_whole;
    Text text;
    switch (sign) {
    case '"':
        if (read_text(json, &text)) {
            return true;
        }
        flowt_text_free(&text);
        return false;
    case 't': return reads_word(json, "true");
    case 'f': return reads_word(json, "false");
    case 'n': return reads_word(json, "null");
    case '[':
    case '{': {
        char end = sign == '[' ? ']' : '}';
        json->at++;
        if (goes_deeper(json, NULL)) {
            return true;
        }
        if (!takes(json, end)) {
            do {
                if (sign == '{') {
                    if (read_text(json, &text)) {
                        return true;
                    }
                    flowt_text_free(&text);
                    if (needs(json, ':')) {
                        return true;
                    }
                }
                if (skip_value(json)) {
                    return true;
                }
            } while (takes(json, ','));
            if (needs(json, end)) {
                return true;
            }
        }
        json->depth--;
        return false;
    }
    default: return skip_number(json, &is_whole);
    }
}

static bool read_value(Json *json, char *value, const Description *is, bool is_new,
                       const JsonStep *step);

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

static bool wrong_kind(Json *json, const JsonStep *step, const char *wanted) {
    char sign = next_sign(json);
    char why[96];
    if (skip_value(json)) {
        return true;
    }
    snprintf(why, sizeof why, "is %s, and not %s.", kind_of(sign), wanted);
    return unfit(json, step, why);
}

static bool read_json_whole(Json *json, char *value, const Description *is, const JsonStep *step) {
    char sign = next_sign(json);
    if (sign != '-' && !is_digit_at(json)) {
        return wrong_kind(json, step, "a number");
    }
    const char *start = json->at;
    bool is_whole;
    if (skip_number(json, &is_whole)) {
        return true;
    }
    bool is_negative = *start == '-';
    uint64_t size = 0;
    bool fits = true;
    if (is_whole) {
        for (const char *at = start + is_negative; at < json->at; at++) {
            uint64_t digit = (uint64_t)(*at - '0');
            fits = fits && !__builtin_mul_overflow(size, 10, &size) &&
                   !__builtin_add_overflow(size, digit, &size);
        }
    } else {
        char *written = resize(NULL, json->at - start + 1);
        memcpy(written, start, (size_t)(json->at - start));
        written[json->at - start] = '\0';
        double number = __builtin_fabs(strtod(written, NULL));
        release(written);
        /* Beyond that every decimal is a whole number. */
        fits = number <= (double)(INT64_C(1) << EXACT_BITS);
        size = fits ? (uint64_t)number : 0;
        if (fits && (double)size != number) {
            return unfit(json, step, "isn't a whole number.");
        }
    }
    int bits = (int)is->size * 8;
    bool has_sign = is->what == IS_WHOLE;
    uint64_t most = has_sign ? (UINT64_C(1) << (bits - 1)) - 1 : UINT64_MAX >> (64 - bits);
    if (is_negative && size > 0) {
        fits = fits && has_sign && size <= most + 1;
    } else {
        fits = fits && size <= most;
    }
    if (!fits) {
        return unfit(json, step, "is a number that doesn't fit here.");
    }
    uint64_t number = is_negative ? 0 - size : size;
    /* The smallest bytes come first on every machine that Flowt builds for. */
    memcpy(value, &number, (size_t)is->size);
    return false;
}

static bool read_json_decimal(Json *json, char *value, const Description *is, const JsonStep *step) {
    char sign = next_sign(json);
    if (sign != '-' && !is_digit_at(json)) {
        return wrong_kind(json, step, "a number");
    }
    const char *start = json->at;
    bool is_whole;
    if (skip_number(json, &is_whole)) {
        return true;
    }
    char *written = resize(NULL, json->at - start + 1);
    memcpy(written, start, (size_t)(json->at - start));
    written[json->at - start] = '\0';
    bool fits;
    if (is->size == 4) {
        float number = strtof(written, NULL);
        fits = __builtin_isfinite(number);
        memcpy(value, &number, sizeof number);
    } else {
        double number = strtod(written, NULL);
        fits = __builtin_isfinite(number);
        memcpy(value, &number, sizeof number);
    }
    release(written);
    return !fits && unfit(json, step, "is a number that doesn't fit here.");
}

static bool read_list(Json *json, char *value, const Description *is, const JsonStep *step) {
    if (next_sign(json) != '[') {
        return wrong_kind(json, step, "a list");
    }
    json->at++;
    if (goes_deeper(json, step)) {
        return true;
    }
    empty(value, is);
    List *list = (List *)value;
    if (!takes(json, ']')) {
        do {
            if (list->count == list->room) {
                flowt_list_grow(list, is->item->size);
            }
            char *item = (char *)list->items + list->count * is->item->size;
            memset(item, 0, (size_t)is->item->size);
            JsonStep inner = {.outer = step, .position = list->count};
            list->count++;
            if (read_value(json, item, is->item, true, &inner)) {
                list->count--;
                return gone(item, is->item);
            }
        } while (takes(json, ','));
        if (needs(json, ']')) {
            return true;
        }
    }
    json->depth--;
    return false;
}

/* The name of an entry, as the type that the map has for them. */
static bool read_key(Json *json, char *key, const Description *is, JsonStep *step) {
    Text name;
    if (read_text(json, &name)) {
        return true;
    }
    if (is->what == IS_TEXT) {
        memcpy(key, &name, sizeof name);
        return false;
    }
    if (is->what == IS_CHOICE) {
        int64_t shape = shape_called(&name, is);
        if (shape < is->shape_count && is->shapes[shape].fields == 0) {
            memset(key, 0, (size_t)is->size);
            memcpy(key, &shape, (size_t)is->detail);
            flowt_text_free(&name);
            return false;
        }
        /* One with fields is JSON in a text. */
        if (shape == is->shape_count && (name.length == 0 || name.letters[0] != '{')) {
            return no_such_shape(json, step->outer, &name);
        }
    }
    /* A number is written in a text here. */
    Json inner = {name.letters, name.letters, name.letters + name.length, 0, json->reason};
    bool failed = read_value(&inner, key, is, true, step);
    if (!failed && inner.at < inner.end) {
        failed = unfit(json, step, "has a name that doesn't fit here.");
    }
    flowt_text_free(&name);
    return failed;
}

static bool read_map(Json *json, char *value, const Description *is, const JsonStep *step) {
    bool is_set = is->what == IS_SET;
    char start = is_set ? '[' : '{';
    char end = is_set ? ']' : '}';
    if (next_sign(json) != start) {
        return wrong_kind(json, step, is_set ? "a list" : "a thing with fields");
    }
    json->at++;
    if (goes_deeper(json, step)) {
        return true;
    }
    empty(value, is);
    if (takes(json, end)) {
        json->depth--;
        return false;
    }
    Map *map = (Map *)value;
    int64_t value_size = is_set ? 0 : is->value->size;
    char *key = resize(NULL, is->item->size + value_size + 1);
    /* Both start where a pointer could be, whatever they are. */
    char *held = is_set ? NULL : resize(NULL, value_size);
    bool failed = false;
    int64_t position = 0;
    do {
        memset(key, 0, (size_t)is->item->size);
        JsonStep inner = {.outer = step, .position = position++};
        if (is_set) {
            failed = read_value(json, key, is->item, true, &inner);
            if (!failed) {
                flowt_set_add(map, key, is->kind);
                continue;
            }
        } else {
            memset(held, 0, (size_t)value_size);
            failed = read_key(json, key, is->item, &inner) || needs(json, ':');
            if (!failed && is->item->what == IS_TEXT) {
                inner.name = ((const Text *)key)->letters;
                inner.length = ((const Text *)key)->length;
            }
            failed = failed || read_value(json, held, is->value, true, &inner);
            if (!failed) {
                flowt_map_store(map, key, held, is->kind);
            } else if (is->value->free != NULL) {
                is->value->free(held);
            }
        }
        if (is->item->free != NULL) {
            is->item->free(key);
        }
    } while (!failed && takes(json, ','));
    release(key);
    release(held);
    if (failed || needs(json, end)) {
        return true;
    }
    json->depth--;
    return false;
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

static bool read_fields(Json *json, char *value, const FieldDescription *fields, int64_t count,
                        bool is_new, const JsonStep *step) {
    if (next_sign(json) != '{') {
        return wrong_kind(json, step, "a thing with fields");
    }
    json->at++;
    if (goes_deeper(json, step)) {
        return true;
    }
    bool *given = (bool *)resize(NULL, count + 1);
    memset(given, 0, (size_t)count + 1);
    bool failed = false;
    if (!takes(json, '}')) {
        do {
            Text name;
            if (read_text(json, &name)) {
                failed = true;
                break;
            }
            int64_t field = 0;
            while (field < count && !is_same_name(fields[field].name, fields[field].length,
                                                  name.letters, name.length)) {
                field++;
            }
            flowt_text_free(&name);
            if (needs(json, ':')) {
                failed = true;
            } else if (field == count) {
                failed = skip_value(json);
            } else {
                const FieldDescription *found = &fields[field];
                JsonStep inner = {.outer = step, .name = found->name, .length = found->length};
                failed = read_value(json, value + found->at, found->is, is_new && !given[field],
                                    &inner);
                given[field] = true;
            }
        } while (!failed && takes(json, ','));
        failed = failed || needs(json, '}');
    }
    for (int64_t field = 0; !failed && is_new && field < count; field++) {
        if (!given[field] && !can_miss(value + fields[field].at, fields[field].is)) {
            JsonStep inner = {
                .outer = step, .name = fields[field].name, .length = fields[field].length};
            failed = unfit(json, &inner, "is missing.");
        }
    }
    release(given);
    json->depth--;
    return failed;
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

/* Says that no shape has this name, and frees the name. */
static bool no_such_shape(Json *json, const JsonStep *step, Text *name) {
    flowt_text_start(json->reason);
    if (step != NULL) {
        add_step(json->reason, step);
        add_words(json->reason, " can't be ");
    } else {
        add_words(json->reason, "This can't be ");
    }
    write_letters(json->reason, name->letters, name->length);
    add_words(json->reason, ".");
    flowt_text_free(name);
    return true;
}

static bool read_choice(Json *json, char *value, const Description *is, const JsonStep *step) {
    char sign = next_sign(json);
    if (sign != '"' && sign != '{') {
        return wrong_kind(json, step, "one of several names");
    }
    bool has_fields = sign == '{';
    if (has_fields) {
        json->at++;
    }
    Text name;
    if (read_text(json, &name)) {
        return true;
    }
    int64_t at = shape_called(&name, is);
    if (at == is->shape_count) {
        return no_such_shape(json, step, &name);
    }
    flowt_text_free(&name);
    const ShapeDescription *shape = &is->shapes[at];
    if (!has_fields && shape->fields > 0) {
        return unfit(json, step, "needs fields after its name.");
    }
    char *made = resize(NULL, is->size);
    memset(made, 0, (size_t)is->size);
    memcpy(made, &at, (size_t)is->detail);
    JsonStep inner = {.outer = step, .name = shape->name, .length = shape->length};
    bool failed = has_fields && (needs(json, ':') ||
                                 read_fields(json, made, is->fields + shape->first_field,
                                             shape->fields, true, &inner) ||
                                 needs(json, '}'));
    if (failed) {
        gone(made, is);
    } else {
        empty(value, is);
        memcpy(value, made, (size_t)is->size);
    }
    release(made);
    return failed;
}

/* Reads what comes next into a value of this type. A new one has only zeros in
 * it. If this fails, the value may have changed, but can be freed. */
static bool read_value(Json *json, char *value, const Description *is, bool is_new,
                       const JsonStep *step) {
    switch (is->what) {
    case IS_WHOLE:
    case IS_POSITIVE: return read_json_whole(json, value, is, step);
    case IS_DECIMAL: return read_json_decimal(json, value, is, step);
    case IS_BOOL: {
        char sign = next_sign(json);
        if (sign != 't' && sign != 'f') {
            return wrong_kind(json, step, "true or false");
        }
        *value = sign == 't';
        return reads_word(json, sign == 't' ? "true" : "false");
    }
    case IS_TEXT: {
        if (next_sign(json) != '"') {
            return wrong_kind(json, step, "a text");
        }
        Text text;
        if (read_text(json, &text)) {
            return true;
        }
        empty(value, is);
        memcpy(value, &text, sizeof text);
        return false;
    }
    case IS_LIST: return read_list(json, value, is, step);
    case IS_MAP:
    case IS_SET: return read_map(json, value, is, step);
    case IS_MAYBE:
        if (next_sign(json) == 'n') {
            empty(value, is);
            return reads_word(json, "null");
        }
        if (!*(const bool *)value) {
            memset(value, 0, (size_t)is->size);
            *(bool *)value = true;
            return read_value(json, value + is->detail, is->item, true, step) && gone(value, is);
        }
        return read_value(json, value + is->detail, is->item, is_new, step);
    case IS_THING: return read_fields(json, value, is->fields, is->field_count, is_new, step);
    case IS_CHOICE: return read_choice(json, value, is, step);
    case IS_APART: {
        char *inner = apart(value, is, &is_new);
        return read_value(json, inner, is->item, is_new, step);
    }
    default: return unfit(json, step, "is something that JSON can't have.");
    }
}

static Json json_in(const Text *page, Text *reason) {
    return (Json){page->letters, page->letters, page->letters + page->length, 0, reason};
}


bool flowt_json_read(Text *reason, void *value, const Text *page, int64_t size,
                     const Description *is) {
    (void)size;
    Json json = json_in(page, reason);
    return read_value(&json, (char *)value, is, false, NULL) ||
           (has_more(&json) && broken(&json));
}

/* Finding */

/* Goes to the value at a path such as "days.0.high", from where `json` is. */
static bool find_value(Json *json, const char *path, int64_t length, const Text *whole) {
    while (length > 0) {
        char sign = next_sign(json);
        const char *best = NULL;
        int64_t used = 0;
        if (sign != '[' && sign != '{') {
            break;
        }
        json->at++;
        int64_t position = 0;
        int64_t wanted = -1;
        int64_t digits = 0;
        while (digits < length && digits < 18 && path[digits] >= '0' && path[digits] <= '9') {
            wanted = (digits == 0 ? 0 : wanted * 10) + (path[digits] - '0');
            digits++;
        }
        if (digits < length && path[digits] != '.') {
            wanted = -1;
        }
        /* The whole of it is read, because a name with a dot in it is better
         * than one that is only a part of that. */
        bool is_empty = takes(json, sign == '[' ? ']' : '}');
        while (!is_empty) {
            int64_t fits = -1;
            if (sign == '{') {
                Text name;
                if (read_text(json, &name)) {
                    return true;
                }
                bool starts = name.length <= length &&
                              memcmp(name.letters, path, (size_t)name.length) == 0;
                if (starts && (name.length == length || path[name.length] == '.')) {
                    fits = name.length;
                }
                flowt_text_free(&name);
                if (needs(json, ':')) {
                    return true;
                }
            } else if (position++ == wanted) {
                fits = digits;
            }
            skip_space(json);
            if (fits >= 0 && (best == NULL || fits >= used)) {
                best = json->at;
                used = fits;
            }
            if (skip_value(json)) {
                return true;
            }
            if (!takes(json, ',')) {
                if (needs(json, sign == '[' ? ']' : '}')) {
                    return true;
                }
                break;
            }
        }
        if (best == NULL) {
            break;
        }
        json->at = best;
        path += used;
        length -= used;
        if (length > 0) {
            path++;
            length--;
        }
    }
    if (length == 0) {
        return false;
    }
    /* Such as a page in HTML, which has no names at all. */
    Json all = *json;
    all.at = all.start;
    all.depth = 0;
    if (skip_value(&all) || (has_more(&all) && broken(&all))) {
        return true;
    }
    flowt_text_start(json->reason);
    add_words(json->reason, "There is no \"");
    flowt_text_add_letters(json->reason, whole->letters, whole->length);
    add_words(json->reason, "\" here.");
    return true;
}

/* The value at a path, as JSON of its own. */
bool flowt_json_find(Text *result, Text *reason, const Text *path, const Text *page) {
    Json json = json_in(page, reason);
    Json all = json;
    if (skip_value(&all) || (has_more(&all) && broken(&all)) ||
        find_value(&json, path->letters, path->length, path)) {
        return true;
    }
    skip_space(&json);
    const char *start = json.at;
    if (skip_value(&json)) {
        return true;
    }
    copy_letters(result, start, json.at - start);
    return false;
}

/* The same, straight into a value. */
bool flowt_json_read_at(Text *reason, void *value, const Text *path, const Text *page,
                        int64_t size, const Description *is) {
    (void)size;
    Json json = json_in(page, reason);
    if (find_value(&json, path->letters, path->length, path)) {
        return true;
    }
    if (path->length == 0) {
        return read_value(&json, (char *)value, is, false, NULL) ||
               (has_more(&json) && broken(&json));
    }
    JsonStep step = {.name = path->letters, .length = path->length};
    return read_value(&json, (char *)value, is, false, &step);
}

/* The items of the list at a path, each as JSON of its own, or the names of the
 * fields. */
static bool parts_of(List *result, Text *reason, const Text *path, const Text *page, char sign) {
    Json json = json_in(page, reason);
    if (find_value(&json, path->letters, path->length, path)) {
        return true;
    }
    JsonStep step = {.name = path->letters, .length = path->length};
    if (next_sign(&json) != sign) {
        return wrong_kind(&json, path->length > 0 ? &step : NULL,
                          sign == '[' ? "a list" : "a thing with fields");
    }
    json.at++;
    char end = sign == '[' ? ']' : '}';
    start_list(result);
    bool failed = false;
    if (!takes(&json, end)) {
        do {
            if (sign == '{') {
                Text name;
                failed = read_text(&json, &name);
                if (!failed) {
                    add_to_list(result, name.letters, name.length);
                    flowt_text_free(&name);
                    failed = needs(&json, ':');
                }
            }
            skip_space(&json);
            const char *start = json.at;
            failed = failed || skip_value(&json);
            if (!failed && sign == '[') {
                add_to_list(result, start, json.at - start);
            }
        } while (!failed && takes(&json, ','));
        failed = failed || needs(&json, end);
    }
    if (failed) {
        flowt_list_free(result, sizeof(Text), free_text);
    }
    return failed;
}

bool flowt_json_items(List *result, Text *reason, const Text *path, const Text *page) {
    return parts_of(result, reason, path, page, '[');
}

bool flowt_json_names(List *result, Text *reason, const Text *path, const Text *page) {
    return parts_of(result, reason, path, page, '{');
}
