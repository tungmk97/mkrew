@router.get("/x")
async def h(b: str):
    cmd = ["convert", b, "out.png"]
    subprocess.run(cmd, check=True)
