@router.post("/x")
async def h(file: UploadFile):
    dest = ROOT / f"{uuid4()}.bin"
    dest.write_bytes(await file.read())
