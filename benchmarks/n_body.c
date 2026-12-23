/* The same steps as n_body.flowt. */

#include <math.h>
#include <stdint.h>
#include <stdio.h>

typedef struct {
    double x, y, z;
    double x_speed, y_speed, z_speed;
    double mass;
} Body;

#define PI 3.141592653589793
#define SUN_MASS (4 * PI * PI)
#define YEAR 365.24

static Body bodies[] = {
    {0, 0, 0, 0, 0, 0, SUN_MASS},
    {4.84143144246472090, -1.16032004402742839, -0.103622044471123109,
     0.00166007664274403694 * YEAR, 0.00769901118419740425 * YEAR,
     -0.0000690460016972063023 * YEAR, 0.000954791938424326609 * SUN_MASS},
    {8.34336671824457987, 4.12479856412430479, -0.403523417114321381,
     -0.00276742510726411831 * YEAR, 0.00499852801234917238 * YEAR,
     0.0000230417297573763929 * YEAR, 0.000285885980666130812 * SUN_MASS},
    {12.8943695621391310, -15.1111514016986312, -0.223307578892655734,
     0.00296460137564761618 * YEAR, 0.00237847173959480950 * YEAR,
     -0.0000296589568540237556 * YEAR, 0.0000436624404335156298 * SUN_MASS},
    {15.3796971148509165, -25.9193146099879641, 0.179258772950371181,
     0.00268067772490389322 * YEAR, 0.00162824170038242295 * YEAR,
     -0.0000951592254519715870 * YEAR, 0.0000515138902046611451 * SUN_MASS},
};

static void balance(Body *bodies, int64_t count) {
    double x = 0, y = 0, z = 0;
    for (int64_t i = 0; i < count; i++) {
        x += bodies[i].x_speed * bodies[i].mass;
        y += bodies[i].y_speed * bodies[i].mass;
        z += bodies[i].z_speed * bodies[i].mass;
    }
    bodies[0].x_speed = -x / bodies[0].mass;
    bodies[0].y_speed = -y / bodies[0].mass;
    bodies[0].z_speed = -z / bodies[0].mass;
}

static double energy(const Body *bodies, int64_t count) {
    double total = 0;
    for (int64_t i = 0; i < count; i++) {
        const Body *a = &bodies[i];
        total += a->mass * (a->x_speed * a->x_speed + a->y_speed * a->y_speed +
                            a->z_speed * a->z_speed) / 2;
        for (int64_t j = i + 1; j < count; j++) {
            const Body *b = &bodies[j];
            double x = a->x - b->x, y = a->y - b->y, z = a->z - b->z;
            total -= a->mass * b->mass / sqrt(x * x + y * y + z * z);
        }
    }
    return total;
}

static void advance(Body *bodies, int64_t count, double time) {
    for (int64_t i = 0; i < count; i++) {
        Body *a = &bodies[i];
        for (int64_t j = i + 1; j < count; j++) {
            Body *b = &bodies[j];
            double x = a->x - b->x, y = a->y - b->y, z = a->z - b->z;
            double square = x * x + y * y + z * z;
            double pull = time / (square * sqrt(square));
            double to_a = b->mass * pull, to_b = a->mass * pull;
            a->x_speed -= x * to_a;
            a->y_speed -= y * to_a;
            a->z_speed -= z * to_a;
            b->x_speed += x * to_b;
            b->y_speed += y * to_b;
            b->z_speed += z * to_b;
        }
    }
    for (int64_t i = 0; i < count; i++) {
        bodies[i].x += time * bodies[i].x_speed;
        bodies[i].y += time * bodies[i].y_speed;
        bodies[i].z += time * bodies[i].z_speed;
    }
}

int main(void) {
    int64_t count = sizeof bodies / sizeof bodies[0];
    balance(bodies, count);
    printf("%.9f\n", energy(bodies, count));
    for (int64_t step = 0; step < 10000000; step++) {
        advance(bodies, count, 0.01);
    }
    printf("%.9f\n", energy(bodies, count));
}
