"""Check published observations offline. Does not run inference."""
import csv
import re
from pathlib import Path
from statistics import median

base = Path(__file__).resolve().parent
def rows(name):
    with (base / (name + ".csv")).open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))

def check(condition, label):
    if not condition:
        raise ValueError(label)

docs = [(base.parent / name).read_text(encoding="utf-8") for name in ("README.md", "README.zh-CN.md")]
for doc in docs:
    for link in re.findall(r"\]\(([^)#]+)\)", doc):
        if link.startswith(("https://", "http://")):
            continue
        check((base.parent / link).is_file(), link)
tables = [[line for line in doc.splitlines() if line.startswith("| ") and line.count("|") > 5] for doc in docs]
check(tables[0][1:6] == tables[1][1:6] and tables[0][7:] == tables[1][7:], "table parity")
tr, models = rows("translations"), rows("models")
check(len(tr) == 24 and len(models) == 5, "model coverage")
for i, m in enumerate(models, 1):
    n = m["model"]
    flags = sum(x[n + "_review_zh"] != "未见明显问题" for x in tr)
    times = [float(m["vulkan%d_s" % j]) for j in (1, 2, 3) if m["vulkan%d_s" % j]]
    expected = [format(float(m["cpu_total_s"]), ".3f"), m["cpu_peak_ws_MiB"], str(flags),
                format(median(times), ".3f") if times else "—", m["peak_dedicated_MiB"] or "—"]
    check([x.strip() for x in tables[0][i].split("|")[2:-1]] == expected, n)
    print(n, *expected)
devices = rows("devices")
check(len(devices) == 5, "device sequence")
for i, row in enumerate(devices, 7):
    warm = median(int(row["warm%d_ms" % j]) for j in (1, 2, 3))
    check(warm == int(row["median_ms"]), "warm median")
    mem = float(row["dedicated_MiB"])
    expected = [row["ocr"] + " / " + row["translation"], row["first_ms"], str(warm),
                str(round(float(row["working_set_MiB"]))), str(round(mem, 2) if mem < 1 else round(mem))]
    check([x.strip() for x in tables[0][i].split("|")[1:-1]] == expected, str(expected))
idle = rows("idle")
check(len(idle) == 10 and all(int(x["idle_ms"]) == 60000 and int(x["remaining_processes"]) == 1
      and float(x["remaining_vram_MiB"]) == 0 for x in idle), "release")
for field, expected in zip(("first_ms", "second_ms", "stop_ms", "remaining_ws_MiB"), (2417.5, 268.5, 345, 5.84)):
    value = round(median(float(x[field]) for x in idle), 2)
    check(value == expected and all(str(expected) in doc for doc in docs), field)
    print(field, value)
tagged = rows("tagged")
check(len(tagged) == 64 and all(x["output"].startswith("[%03d]" % i) and int(x["id"]) == i
      for i, x in enumerate(tagged, 1)), "alignment")
print("OK: links, bilingual tables, 24 inputs, 5 device steps, 10 idle cycles, 64 IDs")
