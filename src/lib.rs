#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-layer-5 — OSI Layer 5 (Session) component.
//!
//! Session lifecycle state machine: establishment, data transfer,
//! graceful/abrupt teardown with validated transitions. Deterministic,
//! std-only, no placeholder behavior.

use std::fmt;

/// Session lifecycle states (OSI Layer 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// No session exists.
    Idle,
    /// Connection establishment in progress (e.g. TCP handshake done).
    Establishing,
    /// Session open; data may flow in both directions.
    Established,
    /// Graceful teardown initiated locally (FIN sent, awaiting peer).
    Closing,
    /// Peer initiated teardown; responding.
    ClosingPeer,
    /// Session terminated cleanly.
    Closed,
}

/// A session entity binding local/peer endpoints with lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: u64,
    pub local: String,
    pub peer: String,
    pub state: SessionState,
    /// Bytes sent / received on this session.
    pub bytes_sent: u64,
    pub bytes_received: u64,
}

impl Session {
    /// Begin a new session in `Establishing`.
    pub fn begin(id: u64, local: impl Into<String>, peer: impl Into<String>) -> Self {
        Self {
            id,
            local: local.into(),
            peer: peer.into(),
            state: SessionState::Establishing,
            bytes_sent: 0,
            bytes_received: 0,
        }
    }

    /// Transition to a new state, enforcing the lifecycle graph.
    pub fn transition(&mut self, to: SessionState) -> Result<(), SessionError> {
        use SessionState::*;
        let ok = matches!(
            (self.state, to),
            (Idle, Establishing)
                | (Establishing, Established)
                | (Establishing, Closed)
                | (Established, Closing)
                | (Established, ClosingPeer)
                | (Established, Closed)
                | (Closing, Closed)
                | (ClosingPeer, Closed)
                | (Closed, Establishing) // session reuse: fresh handshake
        );
        if !ok {
            return Err(SessionError::InvalidTransition {
                from: self.state,
                to,
            });
        }
        self.state = to;
        Ok(())
    }

    /// Record outbound data; only valid while Established.
    pub fn send(&mut self, len: usize) -> Result<(), SessionError> {
        if self.state != SessionState::Established {
            return Err(SessionError::NotEstablished(self.state));
        }
        self.bytes_sent = self.bytes_sent.saturating_add(len as u64);
        Ok(())
    }

    /// Record inbound data; only valid while Established.
    pub fn receive(&mut self, len: usize) -> Result<(), SessionError> {
        if self.state != SessionState::Established {
            return Err(SessionError::NotEstablished(self.state));
        }
        self.bytes_received = self.bytes_received.saturating_add(len as u64);
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        matches!(
            self.state,
            SessionState::Established | SessionState::Closing | SessionState::ClosingPeer
        )
    }

    pub fn total_bytes(&self) -> u64 {
        self.bytes_sent + self.bytes_received
    }
}

/// Session errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionError {
    InvalidTransition {
        from: SessionState,
        to: SessionState,
    },
    NotEstablished(SessionState),
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidTransition { from, to } => {
                write!(f, "invalid session transition {from:?} -> {to:?}")
            }
            Self::NotEstablished(s) => write!(f, "session not established (state {s:?})"),
        }
    }
}

impl std::error::Error for SessionError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrange_act_assert_happy_path() {
        // Arrange
        let mut s = Session::begin(1, "10.0.0.1:5000", "10.0.0.2:80");
        // Act
        s.transition(SessionState::Established).unwrap();
        s.send(100).unwrap();
        s.receive(250).unwrap();
        s.transition(SessionState::Closing).unwrap();
        s.transition(SessionState::Closed).unwrap();
        // Assert
        assert_eq!(s.state, SessionState::Closed);
        assert_eq!(s.total_bytes(), 350);
        assert!(!s.is_open());
    }

    #[test]
    fn invalid_transition_rejected() {
        // Arrange
        let mut s = Session::begin(2, "a", "b");
        // Act / Assert — Closing from Establishing is not in the graph
        assert!(matches!(
            s.transition(SessionState::Closing),
            Err(SessionError::InvalidTransition { .. })
        ));
        // Closed -> Closing also invalid
        let mut s2 = Session::begin(3, "a", "b");
        s2.transition(SessionState::Closed).unwrap();
        assert!(s2.transition(SessionState::Closing).is_err());
    }

    #[test]
    fn data_blocked_when_not_established() {
        // Arrange
        let mut s = Session::begin(4, "a", "b");
        // Act / Assert
        assert!(matches!(
            s.send(10),
            Err(SessionError::NotEstablished(SessionState::Establishing))
        ));
    }

    #[test]
    fn closed_session_can_be_reused() {
        // Arrange
        let mut s = Session::begin(5, "a", "b");
        s.transition(SessionState::Closed).unwrap();
        // Act
        s.transition(SessionState::Establishing).unwrap();
        // Assert
        assert_eq!(s.state, SessionState::Establishing);
    }
}
