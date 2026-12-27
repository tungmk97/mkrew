class Repo:
    def __init__(self, session):
        self.session = session
    async def find(self, name: str):
        return await self.session.execute(text(f"SELECT * FROM t WHERE n = '{name}'"))
@router.get("/x")
async def h(name: str, repo: Repo = Depends(get_repo)):
    return await repo.find(name)
