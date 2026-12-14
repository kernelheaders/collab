# A short answer and a wide 5-column Markdown table in one conversation with
# the person: check bubble sizing, Copy/status placement, and table scrolling
# across wide, short, and narrow Tern viewports.
python3 -I - "$SHOTS" "$COLLAB" <<'PY'
import json
import re
import subprocess
import sys

shots, collab = sys.argv[1], sys.argv[2]


def post(kind: str, body: str) -> int:
    payload = json.dumps({"kind": kind, "body": body})
    subprocess.run(["sh", f"{shots}/mcp.sh", "ann", "post", payload], check=True)
    out = subprocess.check_output([collab, "read", "-n", "10"], text=True)
    ids = re.findall(r"^#(\d+) ann \[", out, flags=re.M)
    assert ids, f"missing ann post in:\n{out}"
    return int(ids[-1])


def say(body: str) -> int:
    out = subprocess.check_output([collab, "say", body], text=True)
    digits = "".join(ch for ch in out if ch.isdigit())
    assert digits, f"missing message id in: {out}"
    return int(digits)


n1 = post("answer", "@robin Hazırım, kontrol ediyorum.")
n2 = say(f"@ann re #{n1}: karşılaştırma tablosunu paylaş")
post(
    "answer",
    f"@robin re #{n2}: Canlı kontrol ve sağlayıcı karşılaştırma tablosu aşağıdadır. "
    "Geniş pencerede tüm sütunlar kesilmeden görünür, dar pencerede ise yalnızca tablo kendi içinde kayar:\n\n"
    "| Modül / Dosya | Sağlayıcı | Bağlam Sınırı | Araç Döngüsü | Doğrulama ve Notlar |\n"
    "|---|---|---|---|---|\n"
    "| `src/harness/openai/compatible.rs` | OpenAI Compatible | `262144` (`context_length`) | `POST /chat/completions` | Sahte sunucu ve canlı uç nokta geçti |\n"
    "| `src/harness/openai/responses.rs` | OpenAI Resmi | `400000` (katalog) | `POST /responses` | Mevcut oturum ve harcama korundu |\n"
    "| `src/tui/compatible.rs` | Terminal + Tern | Bilinmiyorsa uyarı | `apply_patch`, `shell` | Maskeli anahtar ve yenileme doğrulandı |\n\n"
    "| input | tokens | expected |\n"
    "|---|---|---|\n"
    "| `a` | 0 | 1 |\n"
    "| `a\\n` | 1 | 1 |",
)
PY
