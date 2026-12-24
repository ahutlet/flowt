/* Where lines end, and where blocks begin and end, by the spaces at the start of
 * each line. */

#include "tree_sitter/alloc.h"
#include "tree_sitter/parser.h"

enum { NEW_LINE, INDENT, OUTDENT };

/* Nobody can read programs that are deeper. */
enum { DEEPEST = 200 };

typedef struct {
    uint8_t count;
    uint16_t spaces[DEEPEST];
} Blocks;

void *tree_sitter_flowt_external_scanner_create(void) {
    return ts_calloc(1, sizeof(Blocks));
}

void tree_sitter_flowt_external_scanner_destroy(void *given) {
    ts_free(given);
}

unsigned tree_sitter_flowt_external_scanner_serialize(void *given, char *buffer) {
    const Blocks *blocks = (const Blocks *)given;
    unsigned size = 0;
    for (unsigned at = 0; at < blocks->count; at++) {
        buffer[size++] = (char)(blocks->spaces[at] >> 8);
        buffer[size++] = (char)(blocks->spaces[at] & 0xFF);
    }
    return size;
}

void tree_sitter_flowt_external_scanner_deserialize(void *given, const char *buffer,
                                                    unsigned length) {
    Blocks *blocks = (Blocks *)given;
    blocks->count = 0;
    for (unsigned at = 0; at + 1 < length && blocks->count < DEEPEST; at += 2) {
        blocks->spaces[blocks->count++] =
            (uint16_t)((unsigned char)buffer[at] << 8 | (unsigned char)buffer[at + 1]);
    }
}

bool tree_sitter_flowt_external_scanner_scan(void *given, TSLexer *lexer,
                                             const bool *wanted) {
    Blocks *blocks = (Blocks *)given;
    /* After a mistake everything is wanted. Then nothing here would help. */
    if (wanted[NEW_LINE] && wanted[INDENT] && wanted[OUTDENT]) {
        return false;
    }
    /* Inside of brackets none is, and lines go on. */
    if (!wanted[NEW_LINE] && !wanted[INDENT] && !wanted[OUTDENT]) {
        return false;
    }
    /* What comes out has no letters of its own. */
    lexer->mark_end(lexer);
    bool is_at_end = lexer->get_column(lexer) == 0;
    uint16_t spaces = 0;
    /* The deepest comment before the next line of code. It may still belong to
     * the block above it. */
    int32_t comment = -1;
    for (;;) {
        if (lexer->lookahead == '\n') {
            is_at_end = true;
            spaces = 0;
            lexer->advance(lexer, true);
        } else if (lexer->lookahead == ' ') {
            spaces++;
            lexer->advance(lexer, true);
        } else if (lexer->lookahead == '\r') {
            lexer->advance(lexer, true);
        } else if (lexer->lookahead == '#') {
            if (!is_at_end) {
                /* It stands behind code, and the line ends after it. */
                return false;
            }
            comment = comment < 0 ? spaces : comment;
            while (lexer->lookahead != '\n' && !lexer->eof(lexer)) {
                lexer->advance(lexer, true);
            }
        } else if (lexer->eof(lexer)) {
            is_at_end = true;
            spaces = 0;
            break;
        } else {
            break;
        }
    }
    if (!is_at_end) {
        return false;
    }
    uint16_t now = blocks->count == 0 ? 0 : blocks->spaces[blocks->count - 1];
    if (wanted[NEW_LINE]) {
        lexer->result_symbol = NEW_LINE;
        return true;
    }
    if (wanted[INDENT] && spaces > now && blocks->count < DEEPEST) {
        blocks->spaces[blocks->count++] = spaces;
        lexer->result_symbol = INDENT;
        return true;
    }
    if (wanted[OUTDENT] && spaces < now && comment < (int32_t)now) {
        blocks->count--;
        lexer->result_symbol = OUTDENT;
        return true;
    }
    return false;
}
