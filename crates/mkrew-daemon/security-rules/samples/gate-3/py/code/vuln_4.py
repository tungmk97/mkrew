import ast

from fastapi import APIRouter, File, HTTPException, UploadFile

router = APIRouter()


@router.post("/plugins/run")
async def run_plugin(plugin: UploadFile = File(...)):
    source = (await plugin.read()).decode("utf-8")
    try:
        ast.parse(source)
    except SyntaxError:
        raise HTTPException(400, "Plugin does not parse")
    namespace: dict = {}
    exec(compile(source, plugin.filename, "exec"), namespace)
    return {"result": str(namespace.get("result"))}
