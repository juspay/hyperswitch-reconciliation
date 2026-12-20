"""Mint a local operator JWT (HS256) for the local recon backend: secret merchant_id profile_id."""
import base64, hashlib, hmac, json, sys, time
def b64(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()
secret, merchant_id, profile_id = sys.argv[1], sys.argv[2], sys.argv[3]
header = b64(json.dumps({"alg": "HS256", "typ": "JWT"}).encode())
claims = b64(json.dumps({"user_id": "perf-local", "merchant_id": merchant_id, "profile_id": profile_id,
                         "exp": int(time.time()) + 12 * 3600}).encode())
signature = b64(hmac.new(secret.encode(), f"{header}.{claims}".encode(), hashlib.sha256).digest())
print(f"{header}.{claims}.{signature}")
