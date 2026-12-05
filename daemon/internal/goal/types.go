// Package goal holds the goal and job state machines and the interfaces the M2 slices implement.
package goal

import (
	"context"
	"errors"
	"fmt"
	"slices"
)

var (
	ErrNotFound          = errors.New("not found")
	ErrInvalidTransition = errors.New("invalid transition")
)

type GoalState string
type JobState string

const (
	Proposed  GoalState = "proposed"
	Declined  GoalState = "declined"
	Active    GoalState = "active"
	Checking  GoalState = "checking"
	Blocked   GoalState = "blocked"
	Met       GoalState = "met"
	Done      GoalState = "done"
	Cancelled GoalState = "cancelled"
)

const (
	JobPending            JobState = "pending"
	JobQueued             JobState = "queued"
	JobStarting           JobState = "starting"
	JobRunning            JobState = "running"
	JobAwaitingPermission JobState = "awaiting_permission"
	JobCancelling         JobState = "cancelling"
	JobDone               JobState = "done"
	JobBlocked            JobState = "blocked"
	JobFailed             JobState = "failed"
	JobCancelled          JobState = "cancelled"
)

// Mirrors docs/02-architecture.md §4.2 exactly; an unlisted pair is an error.
var goalTransitions = map[GoalState][]GoalState{
	Proposed: {Active, Declined, Cancelled},
	Active:   {Checking, Blocked, Cancelled},
	Checking: {Active, Met, Blocked, Cancelled},
	Blocked:  {Active, Cancelled},
	Met:      {Done, Active},
}

var jobTransitions = map[JobState][]JobState{
	JobPending:            {JobQueued, JobCancelled},
	JobQueued:             {JobStarting, JobCancelled},
	JobStarting:           {JobRunning, JobFailed, JobCancelling},
	JobRunning:            {JobAwaitingPermission, JobDone, JobBlocked, JobFailed, JobCancelling},
	JobAwaitingPermission: {JobRunning, JobCancelling},
	JobCancelling:         {JobCancelled},
	JobFailed:             {JobQueued},
	JobBlocked:            {JobQueued},
}

func CheckGoal(from, to GoalState) error {
	if !slices.Contains(goalTransitions[from], to) {
		return fmt.Errorf("%w: goal %s→%s", ErrInvalidTransition, from, to)
	}
	return nil
}

func CheckJob(from, to JobState) error {
	if !slices.Contains(jobTransitions[from], to) {
		return fmt.Errorf("%w: job %s→%s", ErrInvalidTransition, from, to)
	}
	return nil
}

// Plan is the goal_propose input (docs/03-api-spec.md §5) and the PATCH /goals body.
type Plan struct {
	Title  string      `json:"title"`
	Checks []CheckSpec `json:"checks"`
	Jobs   []JobSpec   `json:"jobs"`
	Limits Limits      `json:"limits"`
}

type CheckSpec struct {
	Kind string         `json:"kind"` // command | http | review
	Spec map[string]any `json:"spec"`
}

type JobSpec struct {
	Key    string   `json:"key"`
	Agent  string   `json:"agent"` // agent name; resolved to an ID when stored
	Kind   string   `json:"kind"`  // edit | review | read
	Source string   `json:"source"`
	Title  string   `json:"title"`
	Brief  string   `json:"brief"`
	Needs  []string `json:"needs"`
}

type Limits struct {
	Minutes int `json:"minutes"`
	Tokens  int `json:"tokens"`
}

// JobReport is the job_report tool input.
type JobReport struct {
	Status  string       `json:"status"` // done | blocked
	Summary string       `json:"summary"`
	Reason  string       `json:"reason"`
	Verdict string       `json:"verdict"` // review jobs: approve | changes
	Notes   []ReviewNote `json:"notes"`
}

type ReviewNote struct {
	File string `json:"file"`
	Line int    `json:"line"`
	Text string `json:"text"`
}

// Executor runs started goals. Implemented by slice 7b; called by the goal handlers (7a) and the checker (7c).
type Executor interface {
	// Start is called after the goal row is already active. It is idempotent and also resumes a goal
	// (blocked → active): it creates the candidate worktree once, starts the loop and schedules jobs.
	Start(ctx context.Context, goalID string) error
	// Cancel stops jobs and checks; the caller has already validated the transition.
	Cancel(ctx context.Context, goalID string) error
	// AddJob queues one more job on a running goal (auto-fix, review, review-note fix). Edit jobs reuse the candidate.
	AddJob(ctx context.Context, goalID string, spec JobSpec) (jobID string, err error)
	// Recover marks interrupted jobs failed and their goals blocked after a daemon restart.
	Recover(ctx context.Context) error
}

// JobReporter records a job_report tool call. Implemented by 7b; called by the MCP tool.
type JobReporter interface {
	Report(ctx context.Context, jobID string, r JobReport) error
}

// Checker is implemented by 7c.
//
//	RunAll: called by the executor in its own goroutine after the goal entered checking and the candidate
//	        sha is recorded. It resets/runs command and http checks, adds the review job through
//	        Executor.AddJob once they pass, and moves the goal checking → met, active (auto-fix) or blocked.
//	JobEnded: called by the executor when a review job reaches done, failed or blocked.
type Checker interface {
	RunAll(ctx context.Context, goalID string)
	JobEnded(ctx context.Context, goalID, jobID string)
}

// Nop satisfies every interface so the daemon runs before a slice lands; each slice replaces its own.
type Nop struct{}

func (Nop) Start(context.Context, string) error                     { return nil }
func (Nop) Cancel(context.Context, string) error                    { return nil }
func (Nop) AddJob(context.Context, string, JobSpec) (string, error) { return "", nil }
func (Nop) Recover(context.Context) error                           { return nil }
func (Nop) Report(context.Context, string, JobReport) error         { return nil }
func (Nop) RunAll(context.Context, string)                          {}
func (Nop) JobEnded(context.Context, string, string)                {}
