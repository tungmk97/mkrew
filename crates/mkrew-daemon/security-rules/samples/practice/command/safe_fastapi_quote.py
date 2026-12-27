@router.get("/x")
async def h(b: str):
    subprocess.run(f"ls {shlex.quote(b)}", shell=True)
