/* Text on its way to functions in C and back. In C it ends with a zero, and in
 * Flowt it has a length and is always UTF-8. */

const char *flowt_c_text(const Text *text) {
    char *copy = resize(NULL, text->length + 1);
    memcpy(copy, text->letters, (size_t)text->length);
    copy[text->length] = '\0';
    return copy;
}

/* NULL for a text that is missing. */
const char *flowt_c_text_if_any(bool there, const Text *text) {
    return there ? flowt_c_text(text) : NULL;
}

void flowt_c_free(const char *copy) {
    release((void *)copy);
}

/* C keeps its text, so this is a copy. */
void flowt_c_text_back(Text *result, const char *text) {
    text = text == NULL ? "" : text;
    copy_outside(result, text, (int64_t)strlen(text));
}
