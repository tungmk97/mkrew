import os
import zipfile
from io import BytesIO

from fastapi import APIRouter, Request
from fastapi.responses import Response

router = APIRouter()
EXPORT_ROOT = "/srv/exports"


@router.get("/exports/bundle")
def bundle(request: Request):
    buffer = BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name in request.query_params.getlist("file"):
            full = os.path.normpath(os.path.join(EXPORT_ROOT, name))
            if os.path.exists(full):
                archive.write(full, arcname=os.path.basename(full))
    return Response(buffer.getvalue(), media_type="application/zip")
