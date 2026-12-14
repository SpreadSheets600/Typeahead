import sys, torch
from train import CTX, VOCAB, Model, stoi

model = Model().cuda().eval()
model.load_state_dict(torch.load("charlm.pt"))


def complete(prefix: str, n: int = 25) -> str:
    ids = [stoi.get(c, 9 if False else stoi[" "]) for c in prefix.lower()]
    out = []

    for _ in range(n):
        x = torch.tensor([ids[-CTX:]]).cuda()

        with torch.no_grad():
            nxt = model(x)[0, -1].argmax().item()

        ids.append(nxt)
        out.append(VOCAB[nxt])

    return "".join(out)


for p in sys.argv[1:]:
    print(f"{p!r:40} -> {complete(p)!r}")
