@router.post("/x")
async def h(file: UploadFile):
    dest = f"/data/{file.filename}"
    with open(dest, "wb") as out:
        shutil.copyfileobj(file.file, out)
