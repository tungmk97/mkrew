import json

from fastapi import APIRouter, File, UploadFile

router = APIRouter()


@router.post("/pipelines/run")
async def run_pipeline(script: UploadFile = File(...)):
    source = (await script.read()).decode("utf-8")
    scope: dict = {"records": []}
    if script.filename.endswith(".py"):
        compiled = compile(source, script.filename, "exec")
        exec(compiled, scope)
    return {"records": json.loads(json.dumps(scope["records"], default=str))}
