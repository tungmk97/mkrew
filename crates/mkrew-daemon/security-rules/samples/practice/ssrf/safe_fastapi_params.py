@router.get("/x")
async def h(q: str):
    r = requests.get("https://api.example.com/s", params={"q": q})
    return r.json()
