@router.get("/x")
async def h(b: str):
    p = await asyncio.create_subprocess_shell(f"ffmpeg -i {b}")
    await p.wait()
