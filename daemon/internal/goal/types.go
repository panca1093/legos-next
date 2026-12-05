// Package goal holds the goal and issue state machines and the interfaces the M2 slices implement.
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
type IssueState string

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
	IssuePending            IssueState = "pending"
	IssueQueued             IssueState = "queued"
	IssueStarting           IssueState = "starting"
	IssueRunning            IssueState = "running"
	IssueAwaitingPermission IssueState = "awaiting_permission"
	IssueCancelling         IssueState = "cancelling"
	IssueDone               IssueState = "done"
	IssueBlocked            IssueState = "blocked"
	IssueFailed             IssueState = "failed"
	IssueCancelled          IssueState = "cancelled"
)

// Mirrors docs/02-architecture.md §4.2 exactly; an unlisted pair is an error.
var goalTransitions = map[GoalState][]GoalState{
	Proposed: {Active, Declined, Cancelled},
	Active:   {Checking, Blocked, Cancelled},
	Checking: {Active, Met, Blocked, Cancelled},
	Blocked:  {Active, Cancelled},
	Met:      {Done, Active},
}

var issueTransitions = map[IssueState][]IssueState{
	IssuePending:            {IssueQueued, IssueCancelled},
	IssueQueued:             {IssueStarting, IssueCancelled, IssueBlocked},
	IssueStarting:           {IssueRunning, IssueFailed, IssueCancelling},
	IssueRunning:            {IssueAwaitingPermission, IssueDone, IssueBlocked, IssueFailed, IssueCancelling, IssuePending},
	IssueAwaitingPermission: {IssueRunning, IssueCancelling},
	IssueCancelling:         {IssueCancelled},
	IssueFailed:             {IssueQueued, IssueCancelled},
	IssueBlocked:            {IssueQueued, IssueCancelled},
}

func CheckGoal(from, to GoalState) error {
	if !slices.Contains(goalTransitions[from], to) {
		return fmt.Errorf("%w: goal %s→%s", ErrInvalidTransition, from, to)
	}
	return nil
}

func CheckIssue(from, to IssueState) error {
	if !slices.Contains(issueTransitions[from], to) {
		return fmt.Errorf("%w: issue %s→%s", ErrInvalidTransition, from, to)
	}
	return nil
}

// Plan is the goal_propose input (docs/03-api-spec.md §5) and the PATCH /goals body.
type Plan struct {
	Title  string      `json:"title"`
	Checks []CheckSpec `json:"checks"`
	Issues []IssueSpec `json:"issues"`
	Limits Limits      `json:"limits"`
}

type CheckSpec struct {
	Kind string         `json:"kind"` // command | http | review
	Spec map[string]any `json:"spec"`
}

type IssueSpec struct {
	Wake      string   `json:"-"`
	Parent    string   `json:"-"` // issue ID of the delegating issue (sub-issues)
	Escalates string   `json:"-"` // issue ID of the blocked sub-issue this issue escalates
	Key       string   `json:"key"`
	Agent     string   `json:"agent"` // agent name; resolved to an ID when stored
	Kind      string   `json:"kind"`  // edit | review | read
	Source    string   `json:"source"`
	Title     string   `json:"title"`
	Brief     string   `json:"brief"`
	Needs     []string `json:"blocked_by"`
}

type Limits struct {
	Minutes int `json:"minutes"`
	Tokens  int `json:"tokens"`
}

// IssueReport is the issue_report tool input.
type IssueReport struct {
	Status  string       `json:"status"` // done | blocked
	Summary string       `json:"summary"`
	Reason  string       `json:"reason"`
	Verdict string       `json:"verdict"` // review issues: approve | changes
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
	// (blocked → active): it creates the candidate worktree once, starts the loop and schedules issues.
	Start(ctx context.Context, goalID string) error
	// Cancel stops issues and checks; the caller has already validated the transition.
	Cancel(ctx context.Context, goalID string) error
	// AddIssue queues one more issue on a running goal (auto-fix, review, review-note fix). Edit issues reuse the candidate.
	AddIssue(ctx context.Context, goalID string, spec IssueSpec) (issueID string, err error)
	// Recover marks interrupted issues failed and their goals blocked after a daemon restart.
	Recover(ctx context.Context) error
}

// IssueReporter records a issue_report tool call. Implemented by 7b; called by the MCP tool.
type IssueReporter interface {
	Report(ctx context.Context, issueID string, r IssueReport) error
}

// Checker is implemented by 7c.
//
//	RunAll: called by the executor in its own goroutine after the goal entered checking and the candidate
//	        sha is recorded. It resets/runs command and http checks, adds the review issue through
//	        Executor.AddIssue once they pass, and moves the goal checking → met, active (auto-fix) or blocked.
//	IssueEnded: called by the executor when a review issue reaches done, failed or blocked.
type Checker interface {
	RunAll(ctx context.Context, goalID string)
	IssueEnded(ctx context.Context, goalID, issueID string)
}

// Nop satisfies every interface so the daemon runs before a slice lands; each slice replaces its own.
type Nop struct{}

func (Nop) Start(context.Context, string) error                         { return nil }
func (Nop) Cancel(context.Context, string) error                        { return nil }
func (Nop) AddIssue(context.Context, string, IssueSpec) (string, error) { return "", nil }
func (Nop) Recover(context.Context) error                               { return nil }
func (Nop) Report(context.Context, string, IssueReport) error           { return nil }
func (Nop) RunAll(context.Context, string)                              {}
func (Nop) IssueEnded(context.Context, string, string)                  {}
