import boto3
from fastapi import APIRouter
from fastapi.responses import RedirectResponse
router = APIRouter()
s3 = boto3.client("s3")

@router.get("/files/{key:path}")
def presigned(key: str):
    url = s3.generate_presigned_url("get_object", Params={"Bucket": "assets", "Key": key}, ExpiresIn=300)
    return RedirectResponse(url)
