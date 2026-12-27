@router.get("/x")
async def h(a: str, b: str):
    if not a.isalnum():
        raise HTTPException(400)
    return subprocess.run(f"git log {b}", shell=True, capture_output=True).stdout
