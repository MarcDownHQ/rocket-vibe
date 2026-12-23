CREATE TABLE `sent_copies` (
	`rid` text NOT NULL,
	`client_id` text NOT NULL,
	`id` text NOT NULL,
	PRIMARY KEY(`rid`, `client_id`, `id`)
);
--> statement-breakpoint
CREATE INDEX `idx_sent_copies_id` ON `sent_copies` (`id`);--> statement-breakpoint
ALTER TABLE `outbox` ADD `sent_as` text;