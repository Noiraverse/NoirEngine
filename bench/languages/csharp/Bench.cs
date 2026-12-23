// The four rules in C#. Usage: bench <rule> <plain|tuned>. See ../README.md for what every version must do.
using System.Diagnostics;
using System.Numerics;

var tuned = args[1] == "tuned";
Func<int, double> run = args[0] switch
{
    "chase" => tuned ? Tuned.Chase : Plain.Chase,
    "follow" => tuned ? Tuned.Follow : Plain.Follow,
    "hits" => tuned ? Tuned.Hits : Plain.Hits,
    "spray" => tuned ? Tuned.Spray : Plain.Spray,
    _ => throw new ArgumentException("unknown rule"),
};
var time = run(args[0] == "hits" ? 120 : 600);
Console.WriteLine($"{time:F6} {Sum.Hash:x8} {Sum.Total:F3}");

static class World
{
    public const float DT = 1f / 60f, PX = 1536, PY = 764;
    public const int Enemies = 10000, Shots = 1000;

    public static double Median(int frames, Action frame)
    {
        var times = new List<double>();
        for (var i = 0; i < frames; i++)
        {
            var start = Stopwatch.GetTimestamp();
            frame();
            var t = Stopwatch.GetElapsedTime(start).TotalMilliseconds;
            if (i >= frames / 2) times.Add(t);
        }
        times.Sort();
        return times[times.Count / 2];
    }
}

class Dice
{
    public int Sx = 1, Sy = 1;
    public void Roll()
    {
        Sx = (Sx * 1229 + 1) % 4096;
        Sy = (Sy * 1013 + 7) % 2039;
    }
    public int Target()
    {
        Roll();
        return Sx * 625 / 256;
    }
}

static class Sum
{
    public static uint Hash;
    public static double Total;
    public static void Add(params ReadOnlySpan<float> values)
    {
        var h = 2166136261u;
        foreach (var v in values)
        {
            h = unchecked((h ^ BitConverter.SingleToUInt32Bits(v)) * 16777619u);
            Total += v;
        }
        Hash = unchecked(Hash + h);
    }
}

// Plain: an object for each enemy, as Unity and Godot scripts have it, and the rule as a loop.

class Thing { public float X, Y, Vx, Vy; }
class Enemy : Thing { public float Speed = 30, Hp = 100; public Enemy? Target; }
class Shot : Thing { public float Damage = 1; public int Life; }

static class Plain
{
    const float DT = World.DT, PX = World.PX, PY = World.PY;

    static List<Enemy> Enemies(Dice dice, float vy)
    {
        var list = new List<Enemy>();
        for (var i = 0; i < World.Enemies; i++)
        {
            dice.Roll();
            list.Add(new Enemy { X = dice.Sx * 0.75f, Y = dice.Sy * 0.75f, Vy = vy });
        }
        return list;
    }
    static void Move<T>(List<T> things) where T : Thing
    {
        foreach (var t in things)
        {
            t.X += t.Vx * DT;
            t.Y += t.Vy * DT;
        }
    }
    static void Walk(Enemy e, float tx, float ty)
    {
        float dx = tx - e.X, dy = ty - e.Y;
        var far = MathF.Sqrt(dx * dx + dy * dy);
        if (far > 4)
        {
            e.Vx = dx / far * e.Speed;
            e.Vy = dy / far * e.Speed;
        }
        else
        {
            e.Vx = 0;
            e.Vy = 0;
        }
    }
    static void Add<T>(List<T> things) where T : Thing
    {
        foreach (var t in things) Sum.Add(t.X, t.Y, t.Vx, t.Vy);
    }

    public static double Chase(int frames)
    {
        var list = Enemies(new Dice(), 0);
        var time = World.Median(frames, () =>
        {
            foreach (var e in list) Walk(e, PX, PY);
            Move(list);
        });
        Add(list);
        return time;
    }
    public static double Follow(int frames)
    {
        var dice = new Dice();
        var list = Enemies(dice, 0);
        foreach (var e in list) e.Target = list[dice.Target()];
        var time = World.Median(frames, () =>
        {
            foreach (var e in list) Walk(e, e.Target!.X, e.Target.Y);
            Move(list);
        });
        Add(list);
        return time;
    }
    public static double Hits(int frames)
    {
        var dice = new Dice();
        var list = Enemies(dice, 15);
        var shots = new List<Shot>();
        for (var i = 0; i < World.Shots; i++)
        {
            dice.Roll();
            shots.Add(new Shot { X = dice.Sx * 0.75f, Y = dice.Sy * 0.75f, Vx = 60 });
        }
        var time = World.Median(frames, () =>
        {
            foreach (var s in shots)
                foreach (var e in list)
                {
                    float dx = e.X - s.X, dy = e.Y - s.Y;
                    if (dx * dx + dy * dy < 64) e.Hp -= s.Damage;
                }
            Move(list);
            Move(shots);
        });
        foreach (var e in list) Sum.Add(e.X, e.Y, e.Hp);
        return time;
    }
    public static double Spray(int frames)
    {
        var dice = new Dice();
        var shots = new List<Shot>();
        var time = World.Median(frames, () =>
        {
            for (var i = 0; i < 100; i++)
            {
                dice.Roll();
                float vx = (dice.Sx - 2048) * 0.125f, vy = (dice.Sy - 1019) * 0.25f;
                shots.Add(new Shot { X = PX, Y = PY, Vx = vx, Vy = vy, Life = 64 + dice.Sx / 64 });
            }
            shots.RemoveAll(s => --s.Life <= 0);
            Move(shots);
        });
        Add(shots);
        return time;
    }
}

// Tuned: one array per field, several at a time with Vector<float>, a grid for the hits, and dead shots swapped with
// the last one. Vector<float> is as wide as the processor allows, so it is 8 numbers on most PCs.

class Columns(int room)
{
    public int Count;
    public float[] X = new float[room], Y = new float[room], Vx = new float[room], Vy = new float[room];

    public void Push(float x, float y, float vx, float vy)
    {
        (X[Count], Y[Count], Vx[Count], Vy[Count]) = (x, y, vx, vy);
        Count++;
    }
    public static Columns Placed(Dice dice, int n, float vx, float vy)
    {
        var c = new Columns(n);
        for (var i = 0; i < n; i++)
        {
            dice.Roll();
            c.Push(dice.Sx * 0.75f, dice.Sy * 0.75f, vx, vy);
        }
        return c;
    }
    public void Move()
    {
        var i = 0;
        for (; i + Vector<float>.Count <= Count; i += Vector<float>.Count)
        {
            (new Vector<float>(X, i) + new Vector<float>(Vx, i) * World.DT).CopyTo(X, i);
            (new Vector<float>(Y, i) + new Vector<float>(Vy, i) * World.DT).CopyTo(Y, i);
        }
        for (; i < Count; i++)
        {
            X[i] += Vx[i] * World.DT;
            Y[i] += Vy[i] * World.DT;
        }
    }
    // The number of enemies is a multiple of 16, so there are no leftovers.
    public void Walk(float[] speed, int i, Vector<float> tx, Vector<float> ty)
    {
        Vector<float> dx = tx - new Vector<float>(X, i), dy = ty - new Vector<float>(Y, i);
        var far = Vector.SquareRoot(dx * dx + dy * dy);
        var moves = Vector.GreaterThan(far, new Vector<float>(4));
        var s = new Vector<float>(speed, i);
        Vector.ConditionalSelect(moves, dx / far * s, Vector<float>.Zero).CopyTo(Vx, i);
        Vector.ConditionalSelect(moves, dy / far * s, Vector<float>.Zero).CopyTo(Vy, i);
    }
    public void Add()
    {
        for (var i = 0; i < Count; i++) Sum.Add(X[i], Y[i], Vx[i], Vy[i]);
    }
}

static class Tuned
{
    const int N = World.Enemies;

    static float[] Filled(int n, float value)
    {
        var column = new float[n];
        Array.Fill(column, value);
        return column;
    }

    public static double Chase(int frames)
    {
        var c = Columns.Placed(new Dice(), N, 0, 0);
        var speed = Filled(N, 30);
        var time = World.Median(frames, () =>
        {
            Vector<float> px = new(World.PX), py = new(World.PY);
            for (var i = 0; i < N; i += Vector<float>.Count) c.Walk(speed, i, px, py);
            c.Move();
        });
        c.Add();
        return time;
    }
    public static double Follow(int frames)
    {
        var dice = new Dice();
        var c = Columns.Placed(dice, N, 0, 0);
        var speed = Filled(N, 30);
        var target = new int[N];
        for (var i = 0; i < N; i++) target[i] = dice.Target();
        var time = World.Median(frames, () =>
        {
            Span<float> tx = stackalloc float[Vector<float>.Count], ty = stackalloc float[Vector<float>.Count];
            for (var i = 0; i < N; i += tx.Length)
            {
                for (var k = 0; k < tx.Length; k++)
                {
                    var at = target[i + k];
                    tx[k] = c.X[at];
                    ty[k] = c.Y[at];
                }
                c.Walk(speed, i, new Vector<float>(tx), new Vector<float>(ty));
            }
            c.Move();
        });
        c.Add();
        return time;
    }
    public static double Hits(int frames)
    {
        const int W = 100, H = 50;
        const float Side = 1f / 32;
        var dice = new Dice();
        var c = Columns.Placed(dice, N, 0, 15);
        var hp = Filled(N, 100);
        var s = Columns.Placed(dice, World.Shots, 60, 0);
        var damage = Filled(World.Shots, 1);
        int[] start = new int[W * H + 1], items = new int[N], cell = new int[N];
        var time = World.Median(frames, () =>
        {
            Array.Clear(start);
            for (var i = 0; i < N; i++)
            {
                var at = (int)(c.Y[i] * Side) * W + (int)(c.X[i] * Side);
                cell[i] = at;
                start[at]++;
            }
            var n = 0;
            for (var i = 0; i < start.Length; i++)
            {
                n += start[i];
                start[i] = n;
            }
            for (var i = N - 1; i >= 0; i--) items[--start[cell[i]]] = i;
            float[] xs = c.X, ys = c.Y;
            for (var k = 0; k < World.Shots; k++)
            {
                float x = s.X[k], y = s.Y[k];
                int left = Math.Max(0, (int)((x - 8) * Side)), right = Math.Min(W - 1, (int)((x + 8) * Side));
                int top = Math.Max(0, (int)((y - 8) * Side)), bottom = Math.Min(H - 1, (int)((y + 8) * Side));
                for (var row = top; row <= bottom; row++)
                {
                    int from = start[row * W + left], to = start[row * W + right + 1];
                    foreach (var i in items.AsSpan(from, to - from))
                    {
                        float dx = xs[i] - x, dy = ys[i] - y;
                        if (dx * dx + dy * dy < 64) hp[i] -= damage[k];
                    }
                }
            }
            c.Move();
            s.Move();
        });
        for (var i = 0; i < N; i++) Sum.Add(c.X[i], c.Y[i], hp[i]);
        return time;
    }
    public static double Spray(int frames)
    {
        var dice = new Dice();
        var c = new Columns(20000);
        var life = new int[20000];
        var time = World.Median(frames, () =>
        {
            for (var i = 0; i < 100; i++)
            {
                dice.Roll();
                life[c.Count] = 64 + dice.Sx / 64;
                c.Push(World.PX, World.PY, (dice.Sx - 2048) * 0.125f, (dice.Sy - 1019) * 0.25f);
            }
            for (var i = 0; i < c.Count;)
            {
                if (--life[i] > 0)
                {
                    i++;
                    continue;
                }
                // The last one comes here and takes its turn next.
                var last = --c.Count;
                (c.X[i], c.Y[i], c.Vx[i], c.Vy[i], life[i]) = (c.X[last], c.Y[last], c.Vx[last], c.Vy[last], life[last]);
            }
            c.Move();
        });
        c.Add();
        return time;
    }
}
