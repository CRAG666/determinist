---- MODULE Det ----
EXTENDS Naturals

CONSTANTS MaxAttempts, MaxDisputes

VARIABLES phase, budget, allowance, disputed

vars == <<phase, budget, allowance, disputed>>

Init ==
    /\ phase = "spec"
    /\ budget = MaxAttempts
    /\ allowance = MaxDisputes
    /\ disputed = FALSE

GateFailed ==
    /\ phase # "red"
    /\ budget > 0
    /\ budget' = budget - 1
    /\ UNCHANGED <<phase, allowance, disputed>>

Hypothesis ==
    /\ budget = 0
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<phase, allowance, disputed>>

SpecVerified ==
    /\ phase = "spec"
    /\ phase' = "red"
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<allowance, disputed>>

CheckFailed ==
    /\ phase = "red"
    /\ ~disputed
    /\ phase' = "green"
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<allowance, disputed>>

NewTestsPassed ==
    /\ phase = "red"
    /\ ~disputed
    /\ phase' = "refactor"
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<allowance, disputed>>

ChecksPassed ==
    /\ phase = "green"
    /\ phase' = "refactor"
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<allowance, disputed>>

CycleVerified ==
    /\ phase = "refactor"
    /\ phase' = "red"
    /\ budget' = MaxAttempts
    /\ allowance' = MaxDisputes
    /\ UNCHANGED disputed

TestDisputed ==
    /\ phase = "green"
    /\ allowance > 0
    /\ phase' = "red"
    /\ budget' = MaxAttempts
    /\ allowance' = allowance - 1
    /\ disputed' = TRUE

TestsCorrected ==
    /\ phase = "red"
    /\ disputed
    /\ disputed' = FALSE
    /\ UNCHANGED <<phase, budget, allowance>>

SpecReopened ==
    /\ phase = "red"
    /\ ~disputed
    /\ phase' = "spec"
    /\ budget' = MaxAttempts
    /\ UNCHANGED <<allowance, disputed>>

Next ==
    \/ GateFailed
    \/ Hypothesis
    \/ SpecVerified
    \/ CheckFailed
    \/ NewTestsPassed
    \/ ChecksPassed
    \/ CycleVerified
    \/ TestDisputed
    \/ TestsCorrected
    \/ SpecReopened

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ phase \in {"spec", "red", "green", "refactor"}
    /\ budget \in Nat
    /\ budget <= MaxAttempts
    /\ allowance \in Nat
    /\ allowance <= MaxDisputes
    /\ disputed \in BOOLEAN

RedIsFresh == phase = "red" => budget = MaxAttempts

DisputedInRed == disputed => phase = "red"

Edges ==
    {
        <<"spec", "red">>,
        <<"red", "spec">>,
        <<"red", "green">>,
        <<"red", "refactor">>,
        <<"green", "refactor">>,
        <<"green", "red">>,
        <<"refactor", "red">>
    }

Moves == [][phase' # phase => <<phase, phase'>> \in Edges]_vars

AttemptCounted ==
    /\ budget' = budget - 1
    /\ phase' = phase

MovedOn ==
    /\ phase' # phase
    /\ budget' = MaxAttempts

Recovered ==
    /\ budget = 0
    /\ budget' = MaxAttempts
    /\ phase' = phase

BudgetSteps ==
    [][
        \/ budget' = budget
        \/ AttemptCounted
        \/ MovedOn
        \/ Recovered
    ]_vars

DisputeCounted ==
    /\ <<phase, phase'>> = <<"green", "red">>
    /\ allowance' = allowance - 1
    /\ disputed'

AllowanceRestored ==
    /\ <<phase, phase'>> = <<"refactor", "red">>
    /\ allowance' = MaxDisputes

AllowanceSteps ==
    [][
        \/ allowance' = allowance
        \/ DisputeCounted
        \/ AllowanceRestored
    ]_vars

DisputeRaised == <<phase, phase'>> = <<"green", "red">>

DisputeSettled ==
    /\ <<phase, phase'>> = <<"red", "red">>
    /\ ~disputed'

FlagSteps ==
    [][
        \/ disputed' = disputed
        \/ DisputeRaised
        \/ DisputeSettled
    ]_vars
====
