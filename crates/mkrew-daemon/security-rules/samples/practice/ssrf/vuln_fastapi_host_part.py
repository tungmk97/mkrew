@router.get("/x")
async def h(tenant: str):
    return requests.get(f"https://{tenant}.example.com/api").json()
