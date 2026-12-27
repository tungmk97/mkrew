@router.get("/x")
async def h(b: str):
    subprocess.run(["git", "log", "--", b], check=True)
