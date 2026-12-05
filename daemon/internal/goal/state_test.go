package goal

import (
	"errors"
	"testing"
)

func TestGoalTransitionsEveryPair(t *testing.T) {
	all := []GoalState{Proposed, Declined, Active, Checking, Blocked, Met, Done, Cancelled}
	allowed := map[[2]GoalState]bool{}
	for from, tos := range goalTransitions {
		for _, to := range tos {
			allowed[[2]GoalState{from, to}] = true
		}
	}
	for _, from := range all {
		for _, to := range all {
			err := CheckGoal(from, to)
			if allowed[[2]GoalState{from, to}] != (err == nil) || (err != nil && !errors.Is(err, ErrInvalidTransition)) {
				t.Fatalf("%s→%s: allowed=%v err=%v", from, to, allowed[[2]GoalState{from, to}], err)
			}
		}
	}
	for _, from := range []GoalState{Proposed, Active, Checking, Blocked} {
		if CheckGoal(from, Cancelled) != nil {
			t.Fatalf("%s must be cancellable", from)
		}
	}
}

func TestJobTransitionsEveryPair(t *testing.T) {
	all := []JobState{JobPending, JobQueued, JobStarting, JobRunning, JobAwaitingPermission, JobCancelling, JobDone, JobBlocked, JobFailed, JobCancelled}
	for _, from := range all {
		for _, to := range all {
			listed := false
			for _, candidate := range jobTransitions[from] {
				listed = listed || candidate == to
			}
			if err := CheckJob(from, to); listed != (err == nil) {
				t.Fatalf("%s→%s: listed=%v err=%v", from, to, listed, err)
			}
		}
	}
}
