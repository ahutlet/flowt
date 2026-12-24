/* The same steps as trees.flowt. */

#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct Tree {
    struct Tree *left;
    struct Tree *right;
} Tree;

static Tree *tree_of(int64_t depth) {
    Tree *tree = malloc(sizeof *tree);
    if (tree == NULL) {
        exit(1);
    }
    *tree = (Tree){0};
    if (depth > 0) {
        tree->left = tree_of(depth - 1);
        tree->right = tree_of(depth - 1);
    }
    return tree;
}

static int64_t size_of(const Tree *tree) {
    int64_t size = 1;
    if (tree->left != NULL) {
        size += size_of(tree->left);
    }
    if (tree->right != NULL) {
        size += size_of(tree->right);
    }
    return size;
}

static void free_tree(Tree *tree) {
    if (tree->left != NULL) {
        free_tree(tree->left);
    }
    if (tree->right != NULL) {
        free_tree(tree->right);
    }
    free(tree);
}

int main(void) {
    int64_t total = 0;
    for (int64_t round = 1; round <= 20; round++) {
        Tree *tree = tree_of(18);
        total += size_of(tree);
        free_tree(tree);
    }
    printf("%" PRId64 "\n", total);
}
