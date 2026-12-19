#!/usr/bin/env python3
"""Create the CI bucket on the S3-compatible server."""

from __future__ import annotations

import datetime
import hashlib
import hmac
import os
import sys
import urllib.error
import urllib.request

EMPTY_SHA256 = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"


def sign(key: bytes, message: str) -> bytes:
    return hmac.new(key, message.encode(), hashlib.sha256).digest()


def main() -> None:
    endpoint = os.environ["IMMICH_S3_ENDPOINT"].rstrip("/")
    bucket = os.environ["IMMICH_S3_BUCKET"]
    access = os.environ["IMMICH_S3_ACCESS_KEY_ID"]
    secret = os.environ["IMMICH_S3_SECRET_ACCESS_KEY"]
    region = os.environ.get("IMMICH_S3_REGION", "us-east-1")
    host = endpoint.split("://", 1)[1]
    now = datetime.datetime.now(datetime.timezone.utc)
    amz_date = now.strftime("%Y%m%dT%H%M%SZ")
    date_stamp = now.strftime("%Y%m%d")
    canonical_uri = f"/{bucket}"
    canonical_headers = (
        f"host:{host}\nx-amz-content-sha256:{EMPTY_SHA256}\nx-amz-date:{amz_date}\n"
    )
    signed_headers = "host;x-amz-content-sha256;x-amz-date"
    canonical = (
        f"PUT\n{canonical_uri}\n\n{canonical_headers}\n{signed_headers}\n{EMPTY_SHA256}"
    )
    scope = f"{date_stamp}/{region}/s3/aws4_request"
    string_to_sign = (
        "AWS4-HMAC-SHA256\n"
        f"{amz_date}\n{scope}\n{hashlib.sha256(canonical.encode()).hexdigest()}"
    )
    date_key = sign(f"AWS4{secret}".encode(), date_stamp)
    region_key = sign(date_key, region)
    service_key = sign(region_key, "s3")
    signing_key = sign(service_key, "aws4_request")
    signature = hmac.new(signing_key, string_to_sign.encode(), hashlib.sha256).hexdigest()
    authorization = (
        f"AWS4-HMAC-SHA256 Credential={access}/{scope}, "
        f"SignedHeaders={signed_headers}, Signature={signature}"
    )
    request = urllib.request.Request(
        f"{endpoint}{canonical_uri}",
        method="PUT",
        headers={
            "Host": host,
            "x-amz-date": amz_date,
            "x-amz-content-sha256": EMPTY_SHA256,
            "Authorization": authorization,
        },
    )
    try:
        with urllib.request.urlopen(request) as response:
            print(f"created bucket {bucket}: {response.status}")
    except urllib.error.HTTPError as error:
        if error.code in (200, 409):
            print(f"bucket {bucket} already exists")
            return
        body = error.read().decode(errors="replace")
        raise SystemExit(f"create bucket failed: {error.code} {body}") from error


if __name__ == "__main__":
    main()
