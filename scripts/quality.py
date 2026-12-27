from PIL import Image
import numpy as np


def compare(a, b):
    delta = a.astype(float) - b
    rmse = np.sqrt(np.mean(delta**2))
    # Non-overlapping 8x8 windows, population moments on BT.709 luma.
    def blocks(rgb):
        y = rgb @ [0.2126, 0.7152, 0.0722]
        h, w = y.shape
        return y.reshape(h//8, 8, w//8, 8).transpose(0, 2, 1, 3).reshape(-1, 64)

    x, y = blocks(a), blocks(b)
    u, v = x.mean(1), y.mean(1)
    cov = (x*y).mean(1) - u*v
    c1, c2 = 2.55**2, 7.65**2
    ssim = np.mean(((2*u*v+c1)*(2*cov+c2)) /
                   ((u*u+v*v+c1)*(x.var(1)+y.var(1)+c2)))
    return dict(rmse=float(rmse), ssim=float(ssim),
                passed=bool(ssim >= .99 and rmse <= 3 and x.std() > 1 and y.std() > 1))


def check(root,height=720,prefix=''):
    metrics = {}
    for tick in [0, 600, 1800]:
        pair = []
        for mode in "AC":
            path = root / mode / f"{prefix}{tick}.bgra"
            rgb = Image.frombytes("RGBA", (height*16//9, height), path.read_bytes(), "raw", "BGRA").convert("RGB")
            rgb.save(path.with_suffix(".png"))
            pair.append(np.asarray(rgb))
        a, b = pair
        diff = np.abs(a.astype(float)-b)
        Image.fromarray(diff.astype("uint8")).save(root / f"diff-{prefix}{tick}.png")
        metrics[tick] = compare(a, b)
    return metrics
