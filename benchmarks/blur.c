/* The same steps as blur.flowt. */

#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    int64_t width, height, count, room;
    int64_t *points;
} Picture;

static bool is_inside(int64_t row, int64_t column, const Picture *picture) {
    return row >= 0 && row < picture->height && column >= 0 && column < picture->width;
}

/* The list grows as it is filled, like the one in Flowt. */
static void add(Picture *picture, int64_t point) {
    if (picture->count == picture->room) {
        picture->room = picture->room == 0 ? 4 : picture->room * 2;
        picture->points = realloc(picture->points, (size_t)picture->room * sizeof *picture->points);
        if (picture->points == NULL) {
            exit(1);
        }
    }
    picture->points[picture->count++] = point;
}

static Picture blurred(const Picture *picture) {
    Picture new = {.width = picture->width, .height = picture->height};
    for (int64_t row = 0; row < picture->height; row++) {
        for (int64_t column = 0; column < picture->width; column++) {
            int64_t sum = 0;
            for (int64_t near_row = row - 1; near_row <= row + 1; near_row++) {
                for (int64_t near = column - 1; near <= column + 1; near++) {
                    if (is_inside(near_row, near, picture)) {
                        sum += picture->points[near_row * picture->width + near];
                    }
                }
            }
            add(&new, sum / 9);
        }
    }
    return new;
}

int main(void) {
    Picture picture = {.width = 1000, .height = 1000};
    for (int64_t i = 1; i <= 1000 * 1000; i++) {
        add(&picture, i * 7919 % 256);
    }
    for (int round = 0; round < 60; round++) {
        Picture new = blurred(&picture);
        free(picture.points);
        picture = new;
    }
    printf("%" PRId64 "\n", picture.points[500500]);
    free(picture.points);
}
