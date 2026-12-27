@router.get("/x")
async def h(b: str):
    subprocess.run(["bash", "-c", f"ls {b}"])
