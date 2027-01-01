# Forgejo #1751 : IFilterMapper2::RegisterFilter appelé par un programme x86 faisait planter le runtime.
step "IFilterMapper2 inscrit un filtre pour un programme x86 (Forgejo #1751)" sh scripts/test-wow32-filtre.sh
