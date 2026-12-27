import subprocess
from fastapi import APIRouter
router = APIRouter()

@router.post("/deploy/{service}")
def deploy(service: str, tag: str = "latest"):
    script = f"cd /opt/{service} && docker compose pull && IMAGE_TAG={tag} docker compose up -d"
    out = subprocess.run(["bash", "-c", script], capture_output=True, text=True)
    return {"out": out.stdout}
