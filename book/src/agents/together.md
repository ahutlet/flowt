# Working together

You say what the program should do. The agent writes it. You read it and say what is
wrong. That works best like this.

## Ask for what you want, with an example

> Our orders come as lines like "Hill, 12 bags". Show which ones we can fill from 30 bags,
> in order, and what is left at the end.

An example with real numbers is worth more than a long description.

## Read before you run

Ask: "Show me the lines that decide who gets something." In Flowt those lines should make
sense to you as they are:

```flowt
to can_fill bags: Int from stock: Int returns Bool
    return bags <= stock

print can_fill 12 from 30
```

If they don't, say so: "I don't understand this line. Write it more clearly." The agent
should change the program and not only explain it.

## Say changes in your own words

> When there aren't enough bags, give them what is left, and write down how many are
> missing.

A good agent says back what will be different, and asks if you could have meant two
things.

## Look at three things

1. **The numbers at the top.** Are the prices, limits and names right?
2. **Every `otherwise`.** That is what happens when something is missing or fails. Is it
   what you want?
3. **Every `changing`.** That is where something is different afterwards.

## Let it prove it

Say what has to come out, and ask for [tests](/learn/tests): "12 bags from a shed with 30
leave 18. 40 bags fail." You can read those without knowing the program, and `flowt test`
says which of them are true.

Then: "Run it with an order for 0 bags, and with a line that makes no sense." Flowt programs stop
with a clear message instead of a wrong result, but only trying shows what yours does.
