//! Packets between agents and the user: how they are kept and told. Who may send one is in `domain`.

use domain::Result;
use serde_json::{Value, json};

use super::goals::Read;
use super::ports::{Adapters, Event, PacketFilter, Records};
use super::{Work, publish, text};
use crate::ports::{Database, Events, Moment};

async fn tell(tx: &mut impl Events<Event>, packet: &Value, name: &'static str) -> Result<()> {
    let mut topics = vec![
        format!("goal:{}", text(packet, "goal_id")),
        format!("space:{}", text(packet, "space_id")),
        "node".to_owned(),
    ];
    if packet["to"]["kind"] == "human" {
        topics.push("needs".to_owned());
    }
    publish(tx, topics, name, packet).await
}

pub async fn add(tx: &mut (impl Records + Events<Event>), packet: &Value) -> Result<()> {
    tx.add_packet(packet).await?;
    tell(tx, packet, "packet.created").await
}

/// Gives a packet a status. It is told when the status changed or the packet has an answer.
pub async fn change(
    tx: &mut (impl Records + Events<Event> + Moment),
    id: &str,
    status: &str,
    change: impl FnOnce(&mut Value) + Send,
) -> Result<Value> {
    let mut packet = tx.packet(id).await?;
    let before = text(&packet, "status").to_owned();
    packet["status"] = json!(status);
    packet["updated_at"] = json!(tx.now());
    change(&mut packet);
    tx.save_packet(&packet).await?;
    if before != status || packet.get("answer").is_some() {
        tell(tx, &packet, "packet.updated").await?;
    }
    Ok(packet)
}

/// Settles what still waits for the user when a goal closes.
pub async fn settle(tx: &mut (impl Records + Events<Event> + Moment), goal: &str) -> Result<()> {
    for id in tx.waiting_for_user(goal).await? {
        change(tx, &id, "completed", |packet| {
            packet["answer"] = json!("Goal closed");
            packet["completed_by"] = json!("daemon");
        })
        .await?;
    }
    Ok(())
}

/// What running goals ask of the user, in the shape of a question.
pub async fn asked(tx: &mut impl Records) -> Result<Vec<Value>> {
    let packets = tx.asked_of_user().await?;
    Ok(packets
        .into_iter()
        .map(|packet| {
            json!({
                "id": packet["id"], "kind": "packet", "packet_id": packet["id"],
                "packet_type": packet["type"], "goal_id": packet["goal_id"],
                "space_id": packet["space_id"], "from": packet["from"],
                "question": packet["summary"], "summary": packet["summary"],
                "state": "pending", "created_at": packet["created_at"],
            })
        })
        .collect())
}

/// A page of packets, and where the next one starts.
pub struct Page {
    pub items: Vec<Value>,
    pub next_cursor: Option<String>,
}

impl<A: Adapters> Work<A> {
    pub async fn packets(&self, filter: &PacketFilter) -> Read<Page> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut rows = tx.packets(filter).await?;
        let limit = filter.limit as usize;
        let more = rows.len() > limit;
        rows.truncate(limit);
        let next_cursor = rows.last().filter(|_| more).map(|(seq, _)| seq.to_string());
        let items = rows.into_iter().map(|(_, packet)| packet).collect();
        Ok((Page { items, next_cursor }, head))
    }

    pub async fn packet(&self, id: &str) -> Read<Value> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        Ok((tx.packet(id).await?, head))
    }
}
