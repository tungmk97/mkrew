import asyncio
from fastapi import APIRouter, Request
router = APIRouter()

@router.post("/worker/restart")
async def restart(request: Request, reason: str = ""):
    proc = await asyncio.create_subprocess_shell("supervisorctl restart worker")
    await proc.wait()
    request.app.state.audit.append(reason)
    return {"code": proc.returncode}
