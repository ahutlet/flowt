# Can you read it?

A test for someone who has never programmed. Open each example, read it, and
answer without running it. The answers are at the end. Every question that is
hard to answer is a fault in the language, so please open an issue about it.

**[egg_week.flowt](../examples/egg_week.flowt)**

1. When does a coop end up on the list of coops to look at?
2. What would you change to be warned earlier?

**[feed_orders.flowt](../examples/feed_orders.flowt)**

3. What happens to an order that is larger than what is in the shed?
4. The Creek farm wants 25 bags. Does it get them at once?

**[small_inn.flowt](../examples/small_inn.flowt)**

5. Two free rooms have enough beds. Which one does a guest get?
6. How much does Ines save, and where does it say so?
7. What does the program do with a booking for nobody?

**[farm_records.flowt](../examples/farm_records.flowt)**

8. What happens if you add an animal whose name is already taken?
9. Are the animals still there when the program is started again? How can you
   tell?

**[dark_cellar.flowt](../examples/dark_cellar.flowt)**

10. How would you make the coins worth more?

## Answers

1. When its last day has less than half the eggs of its first day.
2. The `/ 2` in `if last < coop.eggs[0] / 2`. With `* 0.8` the warning comes
   once a fifth of the eggs is gone.
3. It waits, and is tried again after the next delivery.
4. No. Hill takes 12 of the 30 bags first, so only 18 are left.
5. The cheaper one.
6. 10 percent, from `discount: 10` in the list of bookings.
7. It prints that a booking needs at least one person, and goes on with the
   next one.
8. The program says so and keeps the old one.
9. Yes. `store animals` saves them to a file, and `load` reads it at the start.
10. Change the 9 in `random from 1 to 9`, in `tile from`.
