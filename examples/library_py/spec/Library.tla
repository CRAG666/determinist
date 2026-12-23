---- MODULE Library ----
EXTENDS Naturals, FiniteSets

CONSTANTS Books, Members, Copies, MaxLoans

VARIABLES available, loans

vars == <<available, loans>>

Borrowers(b) == {m \in Members : <<m, b>> \in loans}
Held(m) == {b \in Books : <<m, b>> \in loans}

Init ==
    /\ available = [b \in Books |-> Copies]
    /\ loans = {}

Loan(m, b) ==
    /\ <<m, b>> \notin loans
    /\ Cardinality(Held(m)) < MaxLoans
    /\ available[b] > 0
    /\ available' = [available EXCEPT ![b] = @ - 1]
    /\ loans' = loans \cup {<<m, b>>}

Return(m, b) ==
    /\ <<m, b>> \in loans
    /\ available' = [available EXCEPT ![b] = @ + 1]
    /\ loans' = loans \ {<<m, b>>}

Next == \E m \in Members, b \in Books : Loan(m, b) \/ Return(m, b)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ available \in [Books -> 0..Copies]
    /\ loans \subseteq Members \X Books

Conservation == \A b \in Books : available[b] + Cardinality(Borrowers(b)) = Copies

LimitRespected == \A m \in Members : Cardinality(Held(m)) <= MaxLoans
====
