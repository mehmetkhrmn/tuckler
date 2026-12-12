"""Uygulamaya gömülen sözcük parçası tablosunu üretir (src-tauri/assets/embed.bin).

Kaynak: minishlab/potion-multilingual-128M (MIT; BAAI/bge-m3'ten damıtılmış statik gömmeler).
https://huggingface.co/minishlab/potion-multilingual-128M

Kullanım: python -I build_embed.py <potion klasörü> <çıktı.bin> [tutulacak parça sayısı]

1. Unigram sözlüğünden Latin harfli (Türkçe/İngilizce için gerekli) en olası parçalar tutulur;
   bütün tek harfler ve "▁" + tek harf de eklenir ki her metin parçalara bölünebilsin.
2. 256 boyut PCA ile 64'e indirilir.
3. Her satır kendi ölçeğiyle int8'e çevrilir.

Dosya biçimi (küçük sonlu):
  "TKE1", u32 parça sayısı, u32 boyut,
  her parça için: u8 bayt uzunluğu, UTF-8 metin, f32 puan (log olasılık), f32 ölçek, boyut × i8.
"""
import json
import re
import struct
import sys

import numpy as np

DIM = 64
MAX_PIECE = 16  # karakter; uygulamadaki Viterbi daha uzun parçaya bakmaz

potion, out = sys.argv[1], sys.argv[2]
keep_n = int(sys.argv[3]) if len(sys.argv) > 3 else 100_000

tok = json.load(open(f"{potion}/tokenizer.json", encoding="utf-8"))
assert tok["model"]["type"] == "Unigram"
vocab = tok["model"]["vocab"]
with open(f"{potion}/model.safetensors", "rb") as f:
    n = struct.unpack("<Q", f.read(8))[0]
    header = json.loads(f.read(n))
    assert header["embeddings"]["dtype"] == "F32"
    E = np.frombuffer(f.read(), dtype=np.float32).reshape(header["embeddings"]["shape"])
assert len(vocab) == E.shape[0]

latin = re.compile(r"[▁a-zA-ZçğıöşüÇĞİÖŞÜâîûêôéèàáíóúñäëïüßæøåœ0-9'’\-\.,!?:;()&%$#@/+*\"]+")
special = {0, 1}  # [PAD], [UNK]
cand = [i for i, (p, _) in enumerate(vocab) if i not in special and len(p) <= MAX_PIECE and latin.fullmatch(p)]
cand.sort(key=lambda i: -vocab[i][1])
keep = set(cand[:keep_n])
keep |= {i for i, (p, _) in enumerate(vocab) if i not in special and (len(p) == 1 or (len(p) == 2 and p[0] == "▁"))}
ids = np.array(sorted(keep))
print("tutulan parça", len(ids))

# PCA (merkezlemeden, denemedeki gibi): rastgele 60 bin satırdan temel yönler.
rng = np.random.default_rng(7)
sample = E[ids[rng.choice(len(ids), min(60_000, len(ids)), replace=False)]].astype(np.float64)
_, _, vt = np.linalg.svd(sample, full_matrices=False)
reduced = E[ids] @ vt[:DIM].T.astype(np.float32)

scale = np.abs(reduced).max(axis=1) / 127.0
scale[scale == 0] = 1.0
q = np.clip(np.round(reduced / scale[:, None]), -127, 127).astype(np.int8)

buf = bytearray(b"TKE1")
buf += struct.pack("<II", len(ids), DIM)
for row, i in enumerate(ids):
    piece = vocab[i][0].encode("utf-8")
    assert len(piece) < 256
    buf += struct.pack("<B", len(piece)) + piece
    buf += struct.pack("<ff", vocab[i][1], scale[row])
    buf += q[row].tobytes()
open(out, "wb").write(buf)
print(f"{len(buf):,} bayt → {out}")
