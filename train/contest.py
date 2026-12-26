"""Rule against network: which tells a busy screen from a ready one?

    python contest.py          train, compare, and write ../src/busy.bin
"""
import itertools
import sys
from concurrent.futures import ProcessPoolExecutor

import numpy as np

import scenes

UNSEEN_BUSY, UNSEEN_MOVING = ["arc", "stripe", "hourglass"], ["ticker", "clock"]
SEEN_BUSY = [k for k in scenes.BUSY if k not in UNSEEN_BUSY]
SEEN_MOVING = [k for k in scenes.MOVING if k not in UNSEEN_MOVING]


def make(job):
    seed, count, busy, moving = job
    out = [scenes.example(seed + i, busy, moving) for i in range(count)]
    return (np.stack([scenes.features(b, f) for b, f, _, _ in out]).astype(np.float16),
            np.array([y for _, _, y, _ in out]), [k for *_, k in out])


def batch(start, count, busy, moving):
    jobs = [(start + i, 250, busy, moving) for i in range(0, count, 250)]
    with ProcessPoolExecutor() as pool:
        parts = list(pool.map(make, jobs))
    return np.concatenate([p[0] for p in parts]), np.concatenate([p[1] for p in parts]), sum((p[2] for p in parts), [])


# ---------------------------------------------------------------- the rule

def clues(x):
    """What a careful hand-written rule would look at."""
    before, now, mean, _ = x.astype(np.float32)
    edges = lambda im: float((np.abs(np.diff(im, axis=0))[:, :-1] + np.abs(np.diff(im, axis=1))[:-1] > .06).mean())
    ys, xs = np.nonzero(mean > .06)
    if len(ys) == 0:
        return edges(before), edges(now), 0, 0, 0
    # Ignore big moving areas; look at the size of what moves.
    return edges(before), edges(now), len(ys), int(np.ptp(ys)) + 1, int(np.ptp(xs)) + 1


def rule(c, k):
    before, now, count, tall, wide = c
    emptied = now < before * k[0] and now < k[1]
    spinner = count >= k[2] and tall <= k[3] and wide <= k[4]
    return emptied or spinner


def tune(cs, y):
    grid = itertools.product([.1, .2, .3, .45, .6], [.01, .02, .035, .05, .08], [3, 6, 12, 25], [12, 18, 24, 32], [14, 24, 40, 80])
    return max(grid, key=lambda k: np.mean([rule(c, k) == t for c, t in zip(cs, y)]))


# ---------------------------------------------------------------- the network

def network():
    from torch import nn
    return nn.Sequential(
        nn.Conv2d(4, 8, 5, 2, 2), nn.ReLU(), nn.Conv2d(8, 16, 3, 2, 1), nn.ReLU(),
        nn.Conv2d(16, 24, 3, 2, 1), nn.ReLU(), nn.Conv2d(24, 32, 3, 2, 1), nn.ReLU(),
        nn.AdaptiveMaxPool2d(1), nn.Flatten(), nn.Linear(32, 1))


def train(x, y, epochs=14):
    import torch
    from torch import nn
    torch.manual_seed(9)
    device = "cuda" if torch.cuda.is_available() else "cpu"
    x, y = torch.tensor(x, device=device).float(), torch.tensor(y, device=device).float()
    net = network().to(device)
    best = torch.optim.AdamW(net.parameters(), 3e-3, weight_decay=1e-3)
    size, steps = 256, epochs * (len(x) // 256)
    plan = torch.optim.lr_scheduler.OneCycleLR(best, 6e-3, total_steps=steps)
    for epoch in range(epochs):
        order, total = torch.randperm(len(x), device=device), 0
        for i in range(0, len(x) - size + 1, size):
            pick = order[i:i + size]
            loss = nn.functional.binary_cross_entropy_with_logits(net(x[pick])[:, 0], y[pick])
            best.zero_grad(); loss.backward(); best.step(); plan.step()
            total += loss.item()
        print(f"  epoch {epoch + 1}: loss {total / (len(x) // size):.4f}", flush=True)
    return net.eval()


def judge(net, x):
    import torch
    device = next(net.parameters()).device
    with torch.no_grad():
        return np.concatenate([net(torch.tensor(x[i:i + 1024], device=device).float())[:, 0].cpu().numpy() for i in range(0, len(x), 1024)])


def report(name, said, y, kinds):
    said, y = np.asarray(said, bool), np.asarray(y, bool)
    print(f"{name:26} right {np.mean(said == y):6.1%}   too early {np.mean(~said[y]):6.1%}   needless wait {np.mean(said[~y]):6.1%}")
    worst = {}
    for k, ok in zip(kinds, said == y):
        worst.setdefault(k, []).append(ok)
    poor = sorted((np.mean(v), k) for k, v in worst.items() if len(v) > 20)[:4]
    print("      hardest: " + ", ".join(f"{k} {m:.0%}" for m, k in poor))


if __name__ == "__main__":
    train_x, train_y, _ = batch(0, 60000, SEEN_BUSY, SEEN_MOVING)
    tests = {"same styles": batch(5_000_000, 6000, SEEN_BUSY, SEEN_MOVING),
             "styles never seen": batch(6_000_000, 6000, UNSEEN_BUSY, UNSEEN_MOVING)}
    print("made", len(train_x), flush=True)
    k = tune([clues(x) for x in train_x[:3000]], train_y[:3000])
    print("rule tuned to", k, flush=True)
    net = train(train_x, train_y)
    for name, (x, y, kinds) in tests.items():
        print("\n" + name)
        report("rule", [rule(clues(v), k) for v in x], y, kinds)
        report("network", judge(net, x) > 0, y, kinds)
    # The one that ships learns every style, and is judged on fresh examples.
    print("\nfinal, all styles")
    more_x, more_y, _ = batch(1_000_000, 40000, UNSEEN_BUSY + scenes.BUSY, scenes.MOVING)
    net = train(np.concatenate([train_x, more_x]), np.concatenate([train_y, more_y]))
    x, y, kinds = batch(7_000_000, 6000, scenes.BUSY, scenes.MOVING)
    report("network", judge(net, x) > 0, y, kinds)
    weights = np.concatenate([p.detach().cpu().numpy().ravel() for p in net.parameters()]).astype("<f4")
    weights.tofile("../src/busy.bin")
    # Two examples with their answers, to prove the Rust copy computes the same.
    pick = [int(np.argmax(y)), int(np.argmin(y))]
    seen = (np.clip(x[pick], 0, 1) * 255).astype(np.uint8)
    seen.tofile("../tests/ground/busy_examples.bin")
    print(len(weights), "numbers; examples score", judge(net, (seen / 255).astype(np.float32)))
